//! The emulator thread: owns the RP2350 machine, paces it against the wall
//! clock, samples the board's LEDs and serves the USB device to the real host
//! over USB/IP.

use std::collections::VecDeque;
use std::io::Write;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rp2350_cli::run::{CoreThreadOptions, Machine, MachineOptions};

use crate::board::{self, BUTTON_PIN, PinDrive};
use crate::usbdev::{DeviceDescriptors, UsbEngine, UsbStats};
use crate::usbip::{
    self, Command, ENODEV, ExportedDevice, OP_REQ_DEVLIST, OP_REQ_IMPORT, encode_ret_submit,
    encode_ret_unlink,
};

/// Bundled default firmware: CircuitPython 10.3.1 for the Pico 2 (RP2350).
pub const DEFAULT_FIRMWARE: &[u8] = include_bytes!("../firmware/circuitpython-10.3.1-pico2.uf2");
pub const DEFAULT_FIRMWARE_NAME: &str = "CircuitPython 10.3.1";
/// Bundled pico-sdk demo (examples/c/picoducky_demo): rainbow LED1, LED0
/// shows the button, the button types "Hello from PicoDucky!".
pub const DEMO_FIRMWARE: &[u8] = include_bytes!("../firmware/picoducky-demo.uf2");
pub const DEMO_FIRMWARE_NAME: &str = "PicoDucky demo (pico-sdk)";

const FLASH_BASE: u32 = 0x1000_0000;
const FLASH_SIZE: usize = 16 * 1024 * 1024;
/// Instructions per scheduling slice (~20 µs at 150 MHz).
const SLICE: u64 = 12_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState {
    Starting,
    Running,
    Paused,
    /// BOOTSEL was held at reset: waiting for a UF2.
    Bootloader,
    Halted(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsbPhase {
    /// "Connect to PC" is off: the board is not plugged in.
    Unplugged,
    /// Plugged in, firmware has not enabled its USB pull-up yet.
    WaitingForDevice,
    /// Reading descriptors so the device can be exported.
    Probing,
    /// Exported, waiting for the OS to import it over USB/IP.
    ReadyToAttach,
    /// The OS imported the device; it is live on the host.
    Attached(String),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct LogLine {
    pub at: Instant,
    pub kind: LogKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Info,
    Usb,
    Warn,
    Error,
}

/// Everything the UI reads. Updated by the emulator thread.
#[derive(Debug, Clone)]
pub struct Shared {
    pub firmware_name: String,
    /// "CircuitPython", "MicroPython" or "" (detected from the image).
    pub firmware_kind: &'static str,
    pub state: RunState,
    pub leds: [[f32; 3]; 2],
    pub pins: Vec<PinDrive>,
    /// Emulated seconds per wall second.
    pub speed: f32,
    /// Million instructions per second.
    pub mips: f32,
    pub uptime_us: u64,
    pub usb_phase: UsbPhase,
    pub usb_desc: Option<DeviceDescriptors>,
    pub usb_stats: UsbStats,
    /// Bumped every time a fresh device is ready to be imported.
    pub export_generation: u64,
    pub usbip_port: u16,
    pub log: VecDeque<LogLine>,
    pub uart: Vec<u8>,
    pub connect: bool,
    pub button: bool,
    pub boot: bool,
    /// Keep firmware timing locked to the wall clock (adaptive CPI).
    pub realtime: bool,
    /// Current clock cycles charged per executed instruction.
    pub cpi: f32,
}

impl Shared {
    fn log(&mut self, kind: LogKind, text: impl Into<String>) {
        let text = text.into();
        log::info!("{text}");
        self.log.push_back(LogLine {
            at: Instant::now(),
            kind,
            text,
        });
        while self.log.len() > 500 {
            self.log.pop_front();
        }
    }
}

pub enum Cmd {
    LoadFirmware(PathBuf),
    LoadDefaultFirmware,
    LoadDemoFirmware,
    /// Copy files/folders into CircuitPython's CIRCUITPY drive, then reset.
    CopyToCircuitPy(Vec<PathBuf>),
    /// Same, with in-memory files (bundled examples).
    CopyFilesToCircuitPy(String, crate::circuitpy::FileSet),
    Reset,
    Button(bool),
    Boot(bool),
    Pause(bool),
    Connect(bool),
    EraseFlash,
    /// true: timers follow the wall clock; false: 1 instruction = 1 cycle.
    SetRealtime(bool),
    Shutdown,
    // From the USB/IP server.
    HostImported(u64, TcpStream, SocketAddr),
    HostCommand(u64, Command),
    HostGone(u64),
}

/// Handle used by the UI.
#[derive(Clone)]
pub struct Emulator {
    pub tx: Sender<Cmd>,
    pub shared: Arc<Mutex<Shared>>,
}

impl Emulator {
    /// Start the emulator thread and the USB/IP server.
    pub fn start(data_dir: PathBuf) -> anyhow::Result<Self> {
        let (tx, rx) = channel();
        let listener = bind_usbip()?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Mutex::new(Shared {
            firmware_name: String::new(),
            firmware_kind: "",
            state: RunState::Starting,
            leds: [[0.0; 3]; 2],
            pins: Vec::new(),
            speed: 0.0,
            mips: 0.0,
            uptime_us: 0,
            usb_phase: UsbPhase::Unplugged,
            usb_desc: None,
            usb_stats: UsbStats::default(),
            export_generation: 0,
            usbip_port: port,
            log: VecDeque::new(),
            uart: Vec::new(),
            connect: false,
            button: false,
            boot: false,
            realtime: true,
            cpi: 1.0,
        }));
        {
            let shared = Arc::clone(&shared);
            let tx = tx.clone();
            thread::Builder::new()
                .name("usbip-server".into())
                .spawn(move || usbip_server(listener, tx, shared))?;
        }
        {
            let shared = Arc::clone(&shared);
            thread::Builder::new()
                .name("rp2350".into())
                .stack_size(16 * 1024 * 1024)
                .spawn(move || {
                    let mut w = Worker::new(rx, shared, data_dir);
                    w.run();
                })?;
        }
        Ok(Self { tx, shared })
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }
}

fn bind_usbip() -> anyhow::Result<TcpListener> {
    // 3240 is the standard USB/IP port; fall back if something else owns it.
    for port in [3240u16, 3241, 3242, 0] {
        if let Ok(l) = TcpListener::bind(("127.0.0.1", port)) {
            return Ok(l);
        }
    }
    anyhow::bail!("could not open a local USB/IP port")
}

/// Accepts USB/IP connections. `OP_REQ_DEVLIST` is answered directly; an
/// accepted `OP_REQ_IMPORT` hands the socket to the emulator thread.
fn usbip_server(listener: TcpListener, tx: Sender<Cmd>, shared: Arc<Mutex<Shared>>) {
    let mut conn_id: u64 = 0;
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_nodelay(true);
        let peer = stream
            .peer_addr()
            .unwrap_or_else(|_| SocketAddr::from(([127, 0, 0, 1], 0)));
        let export = export_info(&shared);
        let Ok((_ver, code, _status)) = usbip::read_op_header(&mut stream) else {
            continue;
        };
        match code {
            OP_REQ_DEVLIST => {
                let _ = stream.write_all(&ExportedDevice::devlist_reply(export.as_ref()));
            }
            OP_REQ_IMPORT => {
                let mut busid = [0u8; 32];
                if std::io::Read::read_exact(&mut stream, &mut busid).is_err() {
                    continue;
                }
                let busy = matches!(shared.lock().usb_phase, UsbPhase::Attached(_));
                let ok = export.is_some() && !busy;
                let reply = ExportedDevice::import_reply(if ok { export.as_ref() } else { None });
                if stream.write_all(&reply).is_err() || !ok {
                    continue;
                }
                conn_id += 1;
                let id = conn_id;
                let Ok(reader) = stream.try_clone() else { continue };
                let _ = tx.send(Cmd::HostImported(id, stream, peer));
                let tx2 = tx.clone();
                thread::spawn(move || {
                    let mut reader = reader;
                    loop {
                        match usbip::read_command(&mut reader) {
                            Ok(Some(c)) => {
                                if tx2.send(Cmd::HostCommand(id, c)).is_err() {
                                    return;
                                }
                            }
                            _ => {
                                let _ = tx2.send(Cmd::HostGone(id));
                                return;
                            }
                        }
                    }
                });
            }
            _ => {}
        }
    }
}

fn export_info(shared: &Arc<Mutex<Shared>>) -> Option<ExportedDevice> {
    let s = shared.lock();
    if !matches!(s.usb_phase, UsbPhase::ReadyToAttach | UsbPhase::Attached(_)) {
        return None;
    }
    let d = s.usb_desc.as_ref()?;
    let dev = &d.device;
    if dev.len() < 18 {
        return None;
    }
    Some(ExportedDevice {
        id_vendor: d.vid(),
        id_product: d.pid(),
        bcd_device: d.bcd_device(),
        device_class: dev[4],
        device_subclass: dev[5],
        device_protocol: dev[6],
        configuration_value: 0,
        num_configurations: dev[17],
        interfaces: d
            .interfaces()
            .iter()
            .map(|i| (i.class, i.subclass, i.protocol))
            .collect(),
    })
}

#[derive(Debug)]
enum Probe {
    Idle,
    Settle { until_us: u64 },
    Device(u32),
    ConfigHead(u32),
    ConfigFull(u32),
    Strings(Vec<(u8, u32)>),
    Done,
}

struct Host {
    id: u64,
    stream: TcpStream,
}

struct Worker {
    rx: Receiver<Cmd>,
    shared: Arc<Mutex<Shared>>,
    data_dir: PathBuf,
    machine: Option<Machine>,
    firmware: Vec<u8>,
    engine: UsbEngine,
    probe: Probe,
    probe_started: Instant,
    desc: DeviceDescriptors,
    host: Option<Host>,
    host_conn_id: u64,
    connect: bool,
    paused: bool,
    button: bool,
    boot: bool,
    next_sof_us: u64,
    flash_gen_saved: u32,
    last_flash_save: Instant,
    // Pacing / metrics.
    wall_base: Instant,
    emu_base_us: u64,
    metric_wall: Instant,
    metric_emu_us: u64,
    metric_steps: u64,
    // LED averaging between UI publishes.
    led_acc: [[f32; 3]; 2],
    led_samples: u32,
    next_led_us: u64,
    last_publish: Instant,
    pending_flash: Option<Vec<u8>>,
    inbox: VecDeque<Cmd>,
    quit: bool,
    realtime: bool,
    cpi: f32,
    /// A copy to CIRCUITPY waiting for CircuitPython to create the drive.
    pending_copy: Option<(String, crate::circuitpy::FileSet, Instant)>,
    ctl_wall: Instant,
    ctl_emu_us: u64,
    ctl_slept: Duration,
}

impl Worker {
    fn new(rx: Receiver<Cmd>, shared: Arc<Mutex<Shared>>, data_dir: PathBuf) -> Self {
        let now = Instant::now();
        Self {
            rx,
            shared,
            data_dir,
            machine: None,
            firmware: Vec::new(),
            engine: UsbEngine::new(),
            probe: Probe::Idle,
            probe_started: now,
            desc: DeviceDescriptors::default(),
            host: None,
            host_conn_id: 0,
            connect: false,
            paused: false,
            button: false,
            boot: false,
            next_sof_us: 0,
            flash_gen_saved: 0,
            last_flash_save: now,
            wall_base: now,
            emu_base_us: 0,
            metric_wall: now,
            metric_emu_us: 0,
            metric_steps: 0,
            led_acc: [[0.0; 3]; 2],
            led_samples: 0,
            next_led_us: 0,
            last_publish: now,
            pending_flash: None,
            inbox: VecDeque::new(),
            quit: false,
            realtime: true,
            cpi: 1.0,
            pending_copy: None,
            ctl_wall: now,
            ctl_emu_us: 0,
            ctl_slept: Duration::ZERO,
        }
    }

    fn log(&self, kind: LogKind, text: impl Into<String>) {
        self.shared.lock().log(kind, text);
    }

    fn flash_path(&self) -> PathBuf {
        self.data_dir.join("flash.bin")
    }
    fn firmware_path(&self) -> PathBuf {
        self.data_dir.join("firmware.uf2")
    }
    fn firmware_name_path(&self) -> PathBuf {
        self.data_dir.join("firmware-name.txt")
    }

    fn run(&mut self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        // Restore the last firmware (or the bundled CircuitPython).
        let (fw, name) = match std::fs::read(self.firmware_path()) {
            Ok(b) if !b.is_empty() => (
                b,
                std::fs::read_to_string(self.firmware_name_path())
                    .unwrap_or_else(|_| "firmware.uf2".into())
                    .trim()
                    .to_string(),
            ),
            _ => (DEFAULT_FIRMWARE.to_vec(), DEFAULT_FIRMWARE_NAME.to_string()),
        };
        let kind = firmware_kind(&fw);
        self.firmware = fw;
        let mut sh = self.shared.lock();
        sh.firmware_name = name;
        sh.firmware_kind = kind;
        drop(sh);
        self.boot_machine(true);

        while !self.quit {
            // Commands. Block briefly when there is nothing to run.
            let idle = self.machine.is_none() || self.paused;
            if idle && self.inbox.is_empty() {
                match self.rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(c) => self.inbox.push_back(c),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            while let Ok(c) = self.rx.try_recv() {
                self.inbox.push_back(c);
            }
            while let Some(c) = self.inbox.pop_front() {
                if !self.handle(c) {
                    self.quit = true;
                    break;
                }
            }
            if self.quit {
                break;
            }
            if idle {
                self.publish(true);
                self.maybe_save_flash(false);
                continue;
            }
            self.run_slice();
        }
        self.shutdown();
    }

    /// Adaptive timing: charge more clock cycles per executed instruction
    /// when the host can't keep up, so the firmware's timers, delays, LED
    /// animations and USB timing follow the wall clock.
    fn tune_cpi(&mut self, now_us: u64) {
        let wall = self.ctl_wall.elapsed();
        if wall < Duration::from_millis(200) {
            return;
        }
        let emu = now_us.saturating_sub(self.ctl_emu_us) as f32 / 1e6;
        let ratio = emu / wall.as_secs_f32();
        let slept = self.ctl_slept.as_secs_f32() / wall.as_secs_f32();
        self.ctl_wall = Instant::now();
        self.ctl_emu_us = now_us;
        self.ctl_slept = Duration::ZERO;
        if !self.realtime {
            return;
        }
        let old = self.cpi;
        if ratio < 0.97 && slept < 0.02 {
            self.cpi = (self.cpi * (1.0 / ratio.max(0.05)).min(1.8)).min(48.0);
        } else if slept > 0.08 && self.cpi > 1.0 {
            // Spare time: give the guest more instructions per emulated second.
            self.cpi = (self.cpi * (1.0 - slept.min(0.5) * 0.6)).max(1.0);
        }
        if (self.cpi - old).abs() > 0.001 {
            if let Some(m) = &mut self.machine {
                m.set_cycles_per_instruction(self.cpi);
            }
            self.shared.lock().cpi = self.cpi;
        }
    }

    fn shutdown(&mut self) {
        self.drop_host("emulator closed");
        self.maybe_save_flash(true);
    }

    /// Returns `false` to stop the thread.
    fn handle(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Shutdown => return false,
            Cmd::LoadFirmware(path) => match std::fs::read(&path) {
                Ok(bytes) => {
                    let name = path
                        .file_name()
                        .map_or_else(|| "firmware".into(), |n| n.to_string_lossy().to_string());
                    self.install_firmware(bytes, &name);
                }
                Err(e) => self.log(LogKind::Error, format!("Couldn't read {}: {e}", path.display())),
            },
            Cmd::LoadDefaultFirmware => {
                self.install_firmware(DEFAULT_FIRMWARE.to_vec(), DEFAULT_FIRMWARE_NAME);
            }
            Cmd::CopyToCircuitPy(paths) => match crate::circuitpy::collect(&paths) {
                Ok(files) => {
                    let what = paths
                        .iter()
                        .filter_map(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.copy_to_circuitpy(&what, &files);
                }
                Err(e) => self.log(LogKind::Error, format!("Couldn't read files: {e:#}")),
            },
            Cmd::CopyFilesToCircuitPy(what, files) => self.copy_to_circuitpy(&what, &files),
            Cmd::LoadDemoFirmware => {
                self.install_firmware(DEMO_FIRMWARE.to_vec(), DEMO_FIRMWARE_NAME);
            }
            Cmd::Reset => {
                self.log(LogKind::Info, "Reset");
                self.boot_machine(false);
            }
            Cmd::EraseFlash => {
                self.log(LogKind::Warn, "Flash erased (like flash_nuke.uf2), firmware reinstalled");
                self.pending_flash = Some(vec![0xFF; FLASH_SIZE]);
                self.boot_machine(false);
            }
            Cmd::SetRealtime(on) => {
                self.realtime = on;
                if !on {
                    self.cpi = 1.0;
                    if let Some(m) = &mut self.machine {
                        m.set_cycles_per_instruction(1.0);
                    }
                }
                let mut s = self.shared.lock();
                s.realtime = on;
                s.cpi = self.cpi;
                drop(s);
                self.rebase_clock();
            }
            Cmd::Button(b) => {
                self.button = b;
                self.shared.lock().button = b;
                self.apply_button();
            }
            Cmd::Boot(b) => {
                self.boot = b;
                self.shared.lock().boot = b;
                self.apply_button();
            }
            Cmd::Pause(p) => {
                self.paused = p;
                if let Some(_m) = &self.machine {
                    let mut s = self.shared.lock();
                    if p && s.state == RunState::Running {
                        s.state = RunState::Paused;
                    } else if !p && s.state == RunState::Paused {
                        s.state = RunState::Running;
                    }
                }
                self.rebase_clock();
            }
            Cmd::Connect(on) => {
                self.connect = on;
                self.shared.lock().connect = on;
                if on {
                    self.log(LogKind::Usb, "Plugged into the PC");
                    self.set_phase(UsbPhase::WaitingForDevice);
                } else {
                    self.drop_host("unplugged");
                    if let Some(m) = &self.machine {
                        m.usb().host_detach();
                    }
                    self.probe = Probe::Idle;
                    self.log(LogKind::Usb, "Unplugged from the PC");
                    self.set_phase(UsbPhase::Unplugged);
                }
            }
            Cmd::HostImported(id, stream, peer) => {
                self.host_conn_id = id;
                if !matches!(self.current_phase(), UsbPhase::ReadyToAttach) {
                    let _ = stream.shutdown(Shutdown::Both);
                    return true;
                }
                // The reader thread uses the server's own counter; keep them in step.
                self.host = Some(Host { id, stream });
                self.engine = UsbEngine::new();
                self.engine.set_descriptors(&self.desc);
                if let Some(m) = &self.machine {
                    m.usb().host_bus_reset();
                }
                let who = if peer.ip().is_loopback() {
                    "this PC".to_string()
                } else {
                    peer.ip().to_string()
                };
                self.log(LogKind::Usb, format!("Host attached the device ({who})"));
                self.set_phase(UsbPhase::Attached(who));
            }
            Cmd::HostCommand(id, c) => {
                if self.host.as_ref().is_none_or(|h| h.id != id) {
                    return true;
                }
                match c {
                    Command::Submit(s) => {
                        if trace_usb() {
                            eprintln!(
                                "[usb {:>10}] submit #{} ep{}{} len={} setup={:02x?} out={}B iso={} flags={:#x}",
                                self.machine.as_ref().map_or(0, Machine::time_us),
                                s.seqnum, s.ep, if s.dir_in { "in" } else { "out" }, s.length,
                                s.setup, s.out_data.len(), s.iso.len(), s.flags
                            );
                        }
                        if self.machine.is_none() {
                            self.send_completion(&usbip::Completion {
                                seqnum: s.seqnum,
                                status: ENODEV,
                                dir_in: s.dir_in,
                                ..Default::default()
                            });
                        } else {
                            self.engine.submit(s);
                        }
                    }
                    Command::Unlink { seqnum, victim, .. } => {
                        let removed = self.engine.unlink(victim);
                        if trace_usb() {
                            eprintln!("[usb] unlink #{victim} -> {}", if removed { "removed" } else { "already done" });
                        }
                        let status = if removed { usbip::ECONNRESET } else { 0 };
                        self.write_host(&encode_ret_unlink(seqnum, status));
                    }
                }
            }
            Cmd::HostGone(id) => {
                if self.host.as_ref().is_some_and(|h| h.id == id) {
                    self.host = None;
                    self.engine.clear();
                    self.log(LogKind::Usb, "Host released the device");
                    if self.connect {
                        // Let the OS import it again (e.g. after `usbip detach`).
                        self.set_phase(UsbPhase::WaitingForDevice);
                        self.probe = Probe::Idle;
                    }
                }
            }
        }
        true
    }

    fn current_phase(&self) -> UsbPhase {
        self.shared.lock().usb_phase.clone()
    }

    fn set_phase(&self, phase: UsbPhase) {
        let mut s = self.shared.lock();
        if phase == UsbPhase::ReadyToAttach {
            s.export_generation += 1;
        }
        s.usb_phase = phase;
    }

    fn install_firmware(&mut self, bytes: Vec<u8>, name: &str) {
        if let Err(e) = rp2350_core::Uf2Image::from_bytes(&bytes) {
            if !bytes.starts_with(b"\x7fELF") {
                self.log(LogKind::Error, format!("{name} is not a UF2/ELF image: {e:?}"));
                return;
            }
        }
        // The boot ROM reboots into the new image once the copy finishes; the
        // user has let go of BOOT by then.
        self.boot = false;
        self.shared.lock().boot = false;
        let _ = std::fs::write(self.firmware_path(), &bytes);
        let _ = std::fs::write(self.firmware_name_path(), name);
        let kind = firmware_kind(&bytes);
        self.firmware = bytes;
        let mut sh = self.shared.lock();
        sh.firmware_name = name.to_string();
        sh.firmware_kind = kind;
        drop(sh);
        self.log(LogKind::Info, format!("Flashed {name}"));
        self.boot_machine(false);
    }

    fn copy_to_circuitpy(&mut self, what: &str, files: &crate::circuitpy::FileSet) {
        let Some(mut flash) = self.current_flash() else {
            self.log(LogKind::Error, "No flash image yet");
            return;
        };
        match crate::circuitpy::write_files(&mut flash, files) {
            Ok(_) => {
                let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).take(6).collect();
                let more = if files.len() > 6 { format!(" and {} more", files.len() - 6) } else { String::new() };
                self.log(
                    LogKind::Info,
                    format!("Copied {what} to CIRCUITPY ({}{more}); restarting the board", names.join(", ")),
                );
                self.pending_flash = Some(flash);
                self.boot_machine(false);
            }
            Err(e) => {
                let first_boot = self.shared.lock().firmware_kind == "CircuitPython"
                    && crate::circuitpy::find(&flash).is_none();
                if first_boot && self.pending_copy.is_none() {
                    // Fresh flash: CircuitPython creates CIRCUITPY on its first boot.
                    self.log(LogKind::Info, format!("Waiting for CircuitPython to create CIRCUITPY before copying {what}…"));
                    self.pending_copy = Some((what.to_string(), files.clone(), Instant::now()));
                } else {
                    self.log(LogKind::Error, format!("Copy to CIRCUITPY failed: {e:#}"));
                }
            }
        }
    }

    fn retry_pending_copy(&mut self) {
        let Some((what, files, since)) = self.pending_copy.take() else { return };
        let ready = self
            .machine
            .as_ref()
            .and_then(|m| m.flash_handle.read(FLASH_BASE, FLASH_SIZE).ok())
            .is_some_and(|f| crate::circuitpy::find(&f).is_some());
        let booted = self.machine.as_ref().is_some_and(|m| m.time_us() > 6_000_000);
        if ready && booted {
            self.copy_to_circuitpy(&what, &files);
        } else if since.elapsed() < Duration::from_secs(90) {
            self.pending_copy = Some((what, files, since));
        } else {
            self.log(LogKind::Error, "CircuitPython never created CIRCUITPY; copy cancelled");
        }
    }

    fn current_flash(&self) -> Option<Vec<u8>> {
        if let Some(p) = &self.pending_flash {
            return Some(p.clone());
        }
        if let Some(m) = &self.machine {
            return m.flash_handle.read(FLASH_BASE, FLASH_SIZE).ok();
        }
        match std::fs::read(self.flash_path()) {
            Ok(b) if b.len() == FLASH_SIZE => Some(b),
            _ => None,
        }
    }

    fn maybe_save_flash(&mut self, force: bool) {
        let g = rp2350_core::flash::content_generation();
        if !force && (g == self.flash_gen_saved || self.last_flash_save.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        if let Some(m) = &self.machine {
            if let Ok(bytes) = m.flash_handle.read(FLASH_BASE, FLASH_SIZE) {
                let tmp = self.flash_path().with_extension("tmp");
                if std::fs::write(&tmp, &bytes).is_ok() {
                    let _ = std::fs::rename(&tmp, self.flash_path());
                }
            }
        }
        self.flash_gen_saved = g;
        self.last_flash_save = Instant::now();
    }

    /// Cold boot (power-on or reset): rebuild the chip from flash + firmware.
    fn boot_machine(&mut self, first: bool) {
        let flash = if first {
            match std::fs::read(self.flash_path()) {
                Ok(b) if b.len() == FLASH_SIZE => Some(b),
                _ => Some(vec![0xFF; FLASH_SIZE]),
            }
        } else {
            self.current_flash()
        };
        self.pending_flash = None;
        // A reset drops the USB connection like a real replug.
        self.drop_host("board reset");
        self.machine = None;
        self.engine = UsbEngine::new();
        self.probe = Probe::Idle;
        if self.boot {
            self.shared.lock().state = RunState::Bootloader;
            self.log(
                LogKind::Info,
                "BOOTSEL held at reset: bootloader mode. Drop a .uf2 file to flash it.",
            );
            if let Some(f) = flash {
                self.pending_flash = Some(f);
            }
            self.set_phase(if self.connect {
                UsbPhase::WaitingForDevice
            } else {
                UsbPhase::Unplugged
            });
            return;
        }
        let options = MachineOptions {
            max_cycles: u64::MAX,
            ..MachineOptions::default()
        };
        match Machine::new_with_flash_image(
            &self.firmware,
            &options,
            CoreThreadOptions::default(),
            flash.as_deref(),
        ) {
            Ok(mut m) => {
                m.set_sleep_fast_forward(true);
                m.set_cycles_per_instruction(self.cpi);
                self.machine = Some(m);
                self.apply_button();
                self.paused = false;
                {
                    let mut s = self.shared.lock();
                    s.state = RunState::Running;
                    s.usb_desc = None;
                }
                self.next_sof_us = 0;
                self.next_led_us = 0;
                self.rebase_clock();
                self.set_phase(if self.connect {
                    UsbPhase::WaitingForDevice
                } else {
                    UsbPhase::Unplugged
                });
            }
            Err(e) => {
                let msg = format!("{e:#}");
                self.log(LogKind::Error, format!("Firmware failed to boot: {msg}"));
                self.shared.lock().state = RunState::Halted(msg);
                if let Some(f) = flash {
                    self.pending_flash = Some(f);
                }
            }
        }
    }

    fn apply_button(&self) {
        if let Some(m) = &self.machine {
            let pads = m.peripherals().pads();
            // Button to GND: pressed = low, released = floating (the
            // firmware's pull-up decides, exactly like the real switch).
            if self.button {
                pads.set_external_pin(BUTTON_PIN, false);
            } else {
                pads.release_external_pin(BUTTON_PIN);
            }
            // BOOT ("B") shorts the flash chip-select to ground.
            pads.set_bootsel(self.boot);
        }
    }

    fn rebase_clock(&mut self) {
        self.wall_base = Instant::now();
        self.emu_base_us = self.machine.as_ref().map_or(0, Machine::time_us);
        self.ctl_wall = self.wall_base;
        self.ctl_emu_us = self.emu_base_us;
        self.ctl_slept = Duration::ZERO;
    }

    fn drop_host(&mut self, why: &str) {
        if let Some(h) = self.host.take() {
            let _ = h.stream.shutdown(Shutdown::Both);
            self.log(LogKind::Usb, format!("Device disconnected from host ({why})"));
        }
        self.engine.clear();
    }

    fn write_host(&mut self, bytes: &[u8]) {
        if let Some(h) = &mut self.host {
            if h.stream.write_all(bytes).is_err() {
                self.host = None;
                self.engine.clear();
            }
        }
    }

    fn send_completion(&mut self, c: &usbip::Completion) {
        if trace_usb() {
            eprintln!(
                "[usb {:>10}] done   #{} status={} in={}B out={}B data={:02x?}",
                self.machine.as_ref().map_or(0, Machine::time_us),
                c.seqnum, c.status, c.data.len(), c.out_actual,
                &c.data[..c.data.len().min(16)]
            );
        }
        let bytes = encode_ret_submit(c);
        self.write_host(&bytes);
    }

    fn run_slice(&mut self) {
        let Some(m) = self.machine.as_mut() else { return };
        m.run_cycles(SLICE);
        let now_us = m.time_us();

        // Guest asked for a reset (AIRCR.SYSRESETREQ / watchdog).
        if m.take_system_reset_request() {
            self.log(LogKind::Info, "Firmware reset the chip");
            self.boot_machine(false);
            return;
        }
        if let Some(reason) = m.halt_reason().map(str::to_string) {
            self.log(LogKind::Error, format!("CPU halted: {reason}"));
            self.shared.lock().state = RunState::Halted(reason);
            self.drop_host("CPU halted");
            self.machine_pause_for_halt();
            return;
        }

        // UART output (shown in the Serial panel).
        let uart = m.take_uart_output();
        if !uart.is_empty() {
            let mut s = self.shared.lock();
            s.uart.extend_from_slice(&uart);
            let n = s.uart.len();
            if n > 64 * 1024 {
                s.uart.drain(..n - 64 * 1024);
            }
        }

        // LEDs: average over the frame so fast toggling looks like PWM.
        if now_us >= self.next_led_us {
            self.next_led_us = now_us + 500;
            let leds = board::sample_leds(m);
            for (a, l) in self.led_acc.iter_mut().zip(leds.iter()) {
                for (x, y) in a.iter_mut().zip(l.iter()) {
                    *x += *y;
                }
            }
            self.led_samples += 1;
        }

        self.usb_tick(now_us);
        if self.pending_copy.is_some() && self.last_publish.elapsed() >= Duration::from_millis(16) {
            self.retry_pending_copy();
        }
        self.publish(false);
        self.pace(now_us);
        self.tune_cpi(now_us);
        self.maybe_save_flash(false);
    }

    fn machine_pause_for_halt(&mut self) {
        self.paused = true;
    }

    fn usb_tick(&mut self, now_us: u64) {
        if !self.connect {
            return;
        }
        let Some(m) = self.machine.as_ref() else { return };
        let ctrl = m.usb().clone();
        let visible = ctrl.device_visible();
        let phase = self.current_phase();

        if !visible {
            if !matches!(phase, UsbPhase::WaitingForDevice | UsbPhase::Unplugged) {
                self.drop_host("firmware disconnected USB");
                self.probe = Probe::Idle;
                self.set_phase(UsbPhase::WaitingForDevice);
            }
            return;
        }

        if now_us >= self.next_sof_us {
            self.next_sof_us = now_us + 1000;
            if matches!(phase, UsbPhase::Attached(_) | UsbPhase::Probing) {
                self.engine.start_of_frame(&ctrl);
            }
        }

        match phase {
            UsbPhase::WaitingForDevice => {
                ctrl.host_attach();
                ctrl.host_bus_reset();
                self.probe = Probe::Settle { until_us: now_us + 20_000 };
                self.probe_started = Instant::now();
                self.set_phase(UsbPhase::Probing);
            }
            UsbPhase::Probing => self.probe_step(&ctrl, now_us),
            UsbPhase::Attached(_) => {
                let mut progress = true;
                let mut rounds = 0;
                while progress && rounds < 32 {
                    progress = false;
                    let done = self.engine.service(&ctrl, &mut progress);
                    for c in done {
                        self.send_completion(&c);
                    }
                    rounds += 1;
                }
                if let Some(e) = self.engine.last_error.take() {
                    self.log(LogKind::Warn, format!("USB: {e}"));
                }
            }
            _ => {}
        }
    }

    fn probe_step(&mut self, ctrl: &rp2350_usb::Controller, now_us: u64) {
        let mut progress = true;
        while progress {
            progress = false;
            let _ = self.engine.service(ctrl, &mut progress);
        }
        if self.probe_started.elapsed() > Duration::from_secs(20) {
            self.log(
                LogKind::Warn,
                "USB: the firmware enabled USB but didn't answer descriptor requests; retrying",
            );
            self.engine = UsbEngine::new();
            ctrl.host_bus_reset();
            self.probe = Probe::Settle { until_us: now_us + 20_000 };
            self.probe_started = Instant::now();
            return;
        }
        let probe = std::mem::replace(&mut self.probe, Probe::Idle);
        self.probe = match probe {
            Probe::Idle => Probe::Settle { until_us: now_us + 20_000 },
            Probe::Settle { until_us } => {
                if now_us < until_us {
                    Probe::Settle { until_us }
                } else {
                    self.desc = DeviceDescriptors::default();
                    Probe::Device(self.engine.internal_control_in(get_desc(1, 0, 0, 18)))
                }
            }
            Probe::Device(t) => match self.engine.take_internal(t) {
                None => Probe::Device(t),
                Some(c) if c.status == 0 && c.data.len() >= 18 => {
                    self.desc.device = c.data;
                    self.engine.set_descriptors(&self.desc);
                    Probe::ConfigHead(self.engine.internal_control_in(get_desc(2, 0, 0, 9)))
                }
                Some(c) => self.probe_failed(now_us, &format!("device descriptor (status {})", c.status)),
            },
            Probe::ConfigHead(t) => match self.engine.take_internal(t) {
                None => Probe::ConfigHead(t),
                Some(c) if c.status == 0 && c.data.len() >= 9 => {
                    let total = u16::from_le_bytes([c.data[2], c.data[3]]);
                    Probe::ConfigFull(self.engine.internal_control_in(get_desc(2, 0, 0, total)))
                }
                Some(c) => self.probe_failed(now_us, &format!("config descriptor (status {})", c.status)),
            },
            Probe::ConfigFull(t) => match self.engine.take_internal(t) {
                None => Probe::ConfigFull(t),
                Some(c) if c.status == 0 => {
                    self.desc.config = c.data;
                    self.engine.set_descriptors(&self.desc);
                    let mut want = Vec::new();
                    for (slot, idx) in [(0u8, self.desc.device[14]), (1, self.desc.device[15]), (2, self.desc.device[16])] {
                        if idx != 0 {
                            want.push((slot, self.engine.internal_control_in(get_desc(3, idx, 0x0409, 255))));
                        }
                    }
                    Probe::Strings(want)
                }
                Some(c) => self.probe_failed(now_us, &format!("config descriptor (status {})", c.status)),
            },
            Probe::Strings(mut want) => {
                want.retain(|&(slot, t)| match self.engine.take_internal(t) {
                    None => true,
                    Some(c) => {
                        if c.status == 0 {
                            let s = decode_string(&c.data);
                            match slot {
                                0 => self.desc.manufacturer = s,
                                1 => self.desc.product = s,
                                _ => self.desc.serial = s,
                            }
                        }
                        false
                    }
                });
                if want.is_empty() { Probe::Done } else { Probe::Strings(want) }
            }
            Probe::Done => Probe::Done,
        };
        if matches!(self.probe, Probe::Done) {
            self.probe = Probe::Idle;
            // Start the real host's enumeration from a clean bus reset.
            ctrl.host_bus_reset();
            self.engine = UsbEngine::new();
            self.engine.set_descriptors(&self.desc);
            let d = self.desc.clone();
            let ifaces: Vec<String> = d
                .interfaces()
                .iter()
                .map(|i| crate::usbdev::class_name(i.class, i.subclass, i.protocol).to_string())
                .collect();
            let name = if d.product.is_empty() { "USB device".to_string() } else { d.product.clone() };
            self.log(
                LogKind::Usb,
                format!(
                    "USB device ready: {name} ({:04x}:{:04x}) - {}",
                    d.vid(),
                    d.pid(),
                    ifaces.join(", ")
                ),
            );
            self.shared.lock().usb_desc = Some(d);
            self.set_phase(UsbPhase::ReadyToAttach);
        }
    }

    fn probe_failed(&mut self, now_us: u64, what: &str) -> Probe {
        self.log(LogKind::Warn, format!("USB: reading the {what} failed; retrying"));
        Probe::Settle { until_us: now_us + 100_000 }
    }

    /// Keep emulated time from running ahead of the wall clock.
    fn pace(&mut self, now_us: u64) {
        let emu = now_us.saturating_sub(self.emu_base_us);
        let wall = self.wall_base.elapsed().as_micros() as u64;
        if emu > wall + 2_000 {
            let ahead = Duration::from_micros((emu - wall).min(20_000));
            // Sleep, but wake early for commands (USB traffic, button...).
            let t0 = Instant::now();
            if let Ok(c) = self.rx.recv_timeout(ahead) {
                self.inbox.push_back(c);
            }
            self.ctl_slept += t0.elapsed();
        } else if wall > emu + 250_000 {
            // Busy firmware: the emulator can't keep up. Don't try to catch up
            // later in a burst - just keep going at our own pace.
            self.wall_base = Instant::now();
            self.emu_base_us = now_us;
        }
    }

    fn publish(&mut self, force: bool) {
        if !force && self.last_publish.elapsed() < Duration::from_millis(16) {
            return;
        }
        let elapsed = self.metric_wall.elapsed();
        let (now_us, steps) = self.machine.as_ref().map_or((0, 0), |m| (m.time_us(), m.steps()));
        let leds = if self.led_samples > 0 {
            let n = self.led_samples as f32;
            let mut l = self.led_acc;
            for c in l.iter_mut().flatten() {
                *c /= n;
            }
            Some(l)
        } else {
            None
        };
        self.led_acc = [[0.0; 3]; 2];
        self.led_samples = 0;
        let pins = self.machine.as_mut().map(board::sample_all);
        let mut s = self.shared.lock();
        if let Some(l) = leds {
            s.leds = l;
        }
        if self.machine.is_none() {
            s.leds = [[0.0; 3]; 2];
        }
        if let Some(p) = pins {
            s.pins = p;
        }
        s.uptime_us = now_us;
        s.usb_stats = self.engine.stats;
        if elapsed >= Duration::from_millis(500) {
            let secs = elapsed.as_secs_f32();
            s.speed = now_us.saturating_sub(self.metric_emu_us) as f32 / 1e6 / secs;
            s.mips = steps.saturating_sub(self.metric_steps) as f32 / 1e6 / secs;
            self.metric_wall = Instant::now();
            self.metric_emu_us = now_us;
            self.metric_steps = steps;
        }
        self.last_publish = Instant::now();
    }
}

/// Identify the firmware family from strings in the image.
#[must_use]
pub fn firmware_kind(image: &[u8]) -> &'static str {
    let has = |needle: &[u8]| image.windows(needle.len()).any(|w| w == needle);
    if has(b"CircuitPython") {
        "CircuitPython"
    } else if has(b"MicroPython") {
        "MicroPython"
    } else {
        ""
    }
}

fn trace_usb() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("PD_USB_TRACE").is_some())
}

fn get_desc(kind: u8, index: u8, lang: u16, len: u16) -> [u8; 8] {
    let mut s = [0u8; 8];
    s[0] = 0x80;
    s[1] = 6;
    s[2] = index;
    s[3] = kind;
    s[4..6].copy_from_slice(&lang.to_le_bytes());
    s[6..8].copy_from_slice(&len.to_le_bytes());
    s
}

fn decode_string(d: &[u8]) -> String {
    if d.len() < 2 {
        return String::new();
    }
    let n = (d[0] as usize).min(d.len());
    let units: Vec<u16> = d[2..n]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

/// Where the emulator keeps its flash image and last firmware.
#[must_use]
pub fn default_data_dir() -> PathBuf {
    if cfg!(windows) {
        if let Some(a) = std::env::var_os("APPDATA") {
            return Path::new(&a).join("PicoDuckyEmulator");
        }
    }
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join(".picoducky-emu")
}

