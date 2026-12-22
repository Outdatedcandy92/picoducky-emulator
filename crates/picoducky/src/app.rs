use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Align, Color32, FontId, Frame, Layout, Margin, RichText, Stroke, Ui, vec2};
use pd_emu::attach::{AttachStatus, Attacher};
use pd_emu::board::{PinDrive, pin_label};
use pd_emu::hostinfo::{self, OsDevice};
use pd_emu::runner::{DEFAULT_FIRMWARE_NAME, DEMO_FIRMWARE_NAME, LogKind};
use pd_emu::usbdev::{DeviceDescriptors, UsbStats, class_name};
use pd_emu::{Cmd, Emulator, RunState, UsbPhase};

use crate::board_view::BoardView;
use crate::picker::{PickMode, Picker};
use crate::serial::SerialConsole;
use crate::theme::{self, Pal, semibold};
use crate::widgets::{
    Icon, button, caption, card, chip, icon_button, kv, segmented, status_dot, switch,
};

/// Snapshot of the emulator state for one frame.
struct View {
    firmware: String,
    kind: &'static str,
    state: RunState,
    leds: [[f32; 3]; 2],
    pins: Vec<PinDrive>,
    speed: f32,
    mips: f32,
    uptime_us: u64,
    phase: UsbPhase,
    desc: Option<DeviceDescriptors>,
    stats: UsbStats,
    generation: u64,
    port: u16,
    connect: bool,
    button: bool,
    boot: bool,
    realtime: bool,
    cpi: f32,
    log: Vec<(Instant, LogKind, String)>,
}

#[derive(Default)]
struct PasswordSheet {
    open: bool,
    text: String,
    error: Option<String>,
    waiting: bool,
}

pub struct PicoApp {
    emu: Emulator,
    attacher: Attacher,
    board: BoardView,
    serial: SerialConsole,
    picker: Picker,
    tab: usize,
    pw: PasswordSheet,
    needs_pw: Option<bool>,
    os_devices: Vec<OsDevice>,
    last_scan: Instant,
    confirm_erase: bool,
    is_wsl: bool,
    started: Instant,
    auto_connect: bool,
    attach_error: Option<String>,
    /// Test hook: `PICODUCKY_SCREENSHOT=out.ppm[:seconds]` saves one frame.
    screenshot: Option<(PathBuf, f32, bool)>,
}

impl PicoApp {
    pub fn new(cc: &eframe::CreationContext<'_>, emu: Emulator, auto_connect: bool) -> Self {
        theme::install(&cc.egui_ctx);
        Self {
            emu,
            attacher: Attacher::new(),
            board: BoardView::default(),
            serial: SerialConsole::default(),
            picker: Picker::default(),
            tab: 0,
            pw: PasswordSheet::default(),
            needs_pw: None,
            os_devices: Vec::new(),
            last_scan: Instant::now(),
            confirm_erase: false,
            is_wsl: hostinfo::is_wsl(),
            started: Instant::now(),
            auto_connect,
            attach_error: None,
            screenshot: std::env::var("PICODUCKY_SCREENSHOT").ok().map(|v| {
                let (path, secs) = v
                    .rsplit_once(':')
                    .and_then(|(a, b)| Some((a.to_string(), b.parse().ok()?)))
                    .unwrap_or((v, 4.0));
                (PathBuf::from(path), secs, false)
            }),
        }
    }

    fn snapshot(&self) -> View {
        let s = self.emu.shared.lock();
        View {
            firmware: s.firmware_name.clone(),
            kind: s.firmware_kind,
            state: s.state.clone(),
            leds: s.leds,
            pins: s.pins.clone(),
            speed: s.speed,
            mips: s.mips,
            uptime_us: s.uptime_us,
            phase: s.usb_phase.clone(),
            desc: s.usb_desc.clone(),
            stats: s.usb_stats,
            generation: s.export_generation,
            port: s.usbip_port,
            connect: s.connect,
            button: s.button,
            boot: s.boot,
            realtime: s.realtime,
            cpi: s.cpi,
            log: s
                .log
                .iter()
                .rev()
                .take(300)
                .rev()
                .map(|l| (l.at, l.kind, l.text.clone()))
                .collect(),
        }
    }

    fn flash(&mut self, path: PathBuf) {
        self.emu.send(Cmd::LoadFirmware(path));
    }

    /// Hand the exported device to the operating system when it's ready.
    fn drive_attach(&mut self, v: &View) {
        if let AttachStatus::Failed(e) = self.attacher.status() {
            if e.contains("Wrong password") {
                self.attacher.stop();
                self.pw.waiting = false;
                self.pw.open = true;
                self.pw.error = Some("That password didn't work. Try again.".into());
                self.pw.text.clear();
            } else if self.attach_error.as_deref() != Some(e.as_str()) {
                self.attach_error = Some(e);
            }
            self.attacher.set_status(AttachStatus::Idle);
        }
        if self.pw.waiting && self.attacher.ready() {
            self.pw = PasswordSheet::default();
        }
        if !v.connect
            || v.phase != UsbPhase::ReadyToAttach
            || v.generation == self.attacher.last_generation
        {
            return;
        }
        if matches!(self.attacher.status(), AttachStatus::Unsupported(_)) {
            return;
        }
        if !self.attacher.helper_running() {
            if self.pw.open || self.pw.waiting {
                return;
            }
            let needs = *self
                .needs_pw
                .get_or_insert_with(|| self.attacher.needs_password());
            if needs {
                self.pw.open = true;
            } else if let Err(e) = self.attacher.start_helper(None) {
                self.attach_error = Some(e.to_string());
            }
            return;
        }
        if self.attacher.ready() && self.attacher.attach(v.port).is_ok() {
            self.attacher.last_generation = v.generation;
            self.attach_error = None;
        }
    }
}

impl eframe::App for PicoApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = theme::pal(&ctx);
        let v = self.snapshot();

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        let (fw, other): (Vec<PathBuf>, Vec<PathBuf>) = dropped.into_iter().partition(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("uf2") || e.eq_ignore_ascii_case("elf"))
        });
        if let Some(path) = fw.into_iter().next() {
            self.flash(path);
        } else if !other.is_empty() {
            // Anything else (code.py, lib/, a project folder) goes onto CIRCUITPY.
            self.emu.send(Cmd::CopyToCircuitPy(other));
        }

        if self.auto_connect {
            self.auto_connect = false;
            self.emu.send(Cmd::Connect(true));
        }
        self.drive_attach(&v);
        let live = matches!(v.phase, UsbPhase::Attached(_));
        self.serial
            .poll(live, v.desc.as_ref().map(|d| (d.vid(), d.pid())));
        if self.last_scan.elapsed() > Duration::from_millis(900) {
            self.last_scan = Instant::now();
            self.os_devices = if live {
                hostinfo::os_devices()
            } else {
                Vec::new()
            };
        }

        self.toolbar(ui, &p, &v);
        self.status_bar(ui, &p, &v);
        egui::Panel::right("inspector")
            .exact_size(400.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(p.sidebar)
                    .inner_margin(Margin::same(14))
                    .stroke(Stroke::new(1.0, p.separator)),
            )
            .show(ui, |ui| self.inspector(ui, &p, &v));
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.window).inner_margin(Margin::same(18)))
            .show(ui, |ui| self.main_area(ui, &p, &v));

        self.password_sheet(&ctx, &p);
        if let Some(path) = self.picker.ui(&ctx, &p) {
            match self.picker.mode {
                PickMode::Firmware => self.flash(path),
                PickMode::Project => self.emu.send(Cmd::CopyToCircuitPy(vec![path])),
            }
        }
        self.erase_sheet(&ctx, &p);
        self.screenshot_hook(&ctx);
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.serial.disconnect();
        self.emu.send(Cmd::Shutdown);
        self.attacher.stop();
        std::thread::sleep(Duration::from_millis(150));
    }
}

impl PicoApp {
    fn screenshot_hook(&mut self, ctx: &egui::Context) {
        let Some((path, secs, requested)) = &mut self.screenshot else {
            return;
        };
        if !*requested && self.started.elapsed().as_secs_f32() > *secs {
            // PICODUCKY_SCREENSHOT_EVERY=N keeps refreshing the file every N s.
            match std::env::var("PICODUCKY_SCREENSHOT_EVERY")
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
            {
                Some(every) => *secs += every,
                None => *requested = true,
            }
            let path = path.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |img| {
                    let mut out =
                        format!("P6\n{} {}\n255\n", img.size[0], img.size[1]).into_bytes();
                    for px in &img.pixels {
                        out.extend_from_slice(&[px.r(), px.g(), px.b()]);
                    }
                    let _ = std::fs::write(&path, out);
                }),
            ));
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, p: &Pal, v: &View) {
        egui::Panel::top("toolbar")
            .exact_size(58.0)
            .frame(
                Frame::new()
                    .fill(if p.dark { Color32::from_rgb(0x2A, 0x2A, 0x2D) } else { Color32::from_rgb(0xFA, 0xFA, 0xFC) })
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0, p.separator)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    app_icon(ui, 30.0);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.add_space(1.0);
                        ui.label(RichText::new("PicoDucky").font(semibold(15.0)).color(p.text));
                        ui.label(RichText::new(format!("RP2350 · {}", v.firmware)).size(11.5).color(p.text2));
                    });
                    ui.add_space(18.0);
                    let running = v.state == RunState::Running;
                    let paused = v.state == RunState::Paused;
                    if icon_button(ui, if paused { Icon::Play } else { Icon::Pause }, if paused { "Resume" } else { "Pause" }, false, p)
                        .on_hover_text("Freeze / resume the CPU")
                        .clicked()
                        && (running || paused)
                    {
                        self.emu.send(Cmd::Pause(!paused));
                    }
                    if icon_button(ui, Icon::Reset, "Reset", false, p)
                        .on_hover_text("Press the reset (power-cycle). Hold B while resetting to enter the bootloader.")
                        .clicked()
                    {
                        self.emu.send(Cmd::Reset);
                    }
                    if icon_button(ui, Icon::Download, "Flash .uf2…", true, p).clicked()
                        && let Some(path) = self.picker.request()
                    {
                        self.flash(path);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut on = v.connect;
                        if switch(ui, &mut on, p).changed() {
                            self.emu.send(Cmd::Connect(on));
                            if !on {
                                self.attacher.last_generation = 0;
                                #[cfg(any(windows, target_os = "macos"))]
                                self.attacher.stop();
                            }
                        }
                        ui.label(RichText::new("Plug into PC").font(semibold(13.0)).color(p.text));
                        ui.add_space(10.0);
                        let (col, text) = phase_badge(&v.phase, &self.attacher.status(), p);
                        status_dot(ui, col, text, p);
                    });
                });
            });
    }

    fn status_bar(&mut self, ui: &mut Ui, p: &Pal, v: &View) {
        egui::Panel::bottom("status")
            .exact_size(28.0)
            .frame(Frame::new().fill(p.sidebar).inner_margin(Margin::symmetric(14, 6)).stroke(Stroke::new(1.0, p.separator)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let st = match &v.state {
                        RunState::Running => ("Running", p.green),
                        RunState::Paused => ("Paused", p.orange),
                        RunState::Bootloader => ("Bootloader", p.accent),
                        RunState::Halted(_) => ("Halted", p.red),
                        RunState::Starting => ("Starting", p.text3),
                    };
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, st.1);
                    let t = v.uptime_us / 1_000_000;
                    let speed = if v.speed > 0.0 { format!("{:.2}× real time", v.speed.min(9.99)) } else { "—".into() };
                    ui.label(
                        RichText::new(format!(
                            "{}   ·   150 MHz Cortex-M33   ·   {speed}   ·   {:.0} MIPS   ·   up {:02}:{:02}:{:02}",
                            st.0,
                            v.mips,
                            t / 3600,
                            (t / 60) % 60,
                            t % 60
                        ))
                        .size(11.5)
                        .color(p.text2),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("USB/IP 127.0.0.1:{}", v.port)).size(11.5).color(p.text3));
                        ui.add_space(12.0);
                        let label = if v.realtime {
                            format!("Timing: real-time (CPI {:.1})", v.cpi)
                        } else {
                            "Timing: cycle-accurate".to_string()
                        };
                        let r = ui
                            .add(egui::Label::new(RichText::new(label).size(11.5).color(p.accent)).sense(egui::Sense::click()))
                            .on_hover_text(
                                "Real-time: when the emulator can't run 150 million instructions per second, \
                                 each instruction is charged more clock cycles so timers, delays, LED animations \
                                 and USB timing match the real board. Click to switch to cycle-accurate \
                                 (1 instruction = 1 cycle; timing then runs slower than real life).",
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if r.clicked() {
                            self.emu.send(Cmd::SetRealtime(!v.realtime));
                        }
                    });
                });
            });
    }

    fn main_area(&mut self, ui: &mut Ui, p: &Pal, v: &View) {
        let avail = ui.available_height();
        let board_h = (avail - 200.0).max(300.0);
        card(p).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(board_h);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("PicoDucky V2.2")
                        .font(semibold(14.0))
                        .color(p.text),
                );
                ui.label(RichText::new("top view").size(12.0).color(p.text3));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Click or hold the button (or Space) · right-click latches it",
                        )
                        .size(11.5)
                        .color(p.text3),
                    );
                });
            });
            let running = matches!(v.state, RunState::Running);
            let input = self.board.ui(
                ui,
                p,
                v.leds,
                v.button,
                v.boot,
                running || v.state == RunState::Starting,
            );
            if let Some(b) = input.user {
                self.emu.send(Cmd::Button(b));
            }
            if let Some(b) = input.boot {
                self.emu.send(Cmd::Boot(b));
            }
            let r = ui.min_rect();
            match &v.state {
                RunState::Bootloader => overlay(
                    ui,
                    r,
                    p,
                    "BOOTSEL mode",
                    "The RP2350 is waiting for firmware. Drop a .uf2 file or use Flash .uf2…",
                    p.accent,
                ),
                RunState::Halted(why) => overlay(ui, r, p, "CPU halted", why, p.red),
                RunState::Paused => {
                    overlay(ui, r, p, "Paused", "Press Resume to continue", p.orange)
                }
                _ => {}
            }
        });
        ui.add_space(14.0);
        ui.columns(2, |cols| {
            card(p).show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.set_min_height(130.0);
                ui.horizontal(|ui| {
                    caption(ui, "Firmware", p);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let r = ui
                            .add(egui::Label::new(RichText::new("Erase flash…").size(11.5).color(p.red)).sense(egui::Sense::click()))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Wipe the whole flash (like flash_nuke.uf2)");
                        if r.clicked() {
                            self.confirm_erase = true;
                        }
                    });
                });
                ui.add_space(2.0);
                ui.label(RichText::new(&v.firmware).font(semibold(16.0)).color(p.text));
                ui.label(
                    RichText::new("Runs unmodified on the emulated RP2350: CircuitPython, MicroPython, pico-sdk / TinyUSB…")
                        .size(12.0)
                        .color(p.text2),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if icon_button(ui, Icon::Download, "Flash…", false, p).clicked()
                        && let Some(path) = self.picker.request()
                    {
                        self.flash(path);
                    }
                    if v.firmware != DEFAULT_FIRMWARE_NAME
                        && icon_button(ui, Icon::Chip, "CircuitPython", false, p)
                            .on_hover_text("Install the bundled CircuitPython 10.3.1 for the Pico 2")
                            .clicked()
                    {
                        self.emu.send(Cmd::LoadDefaultFirmware);
                    }
                    if v.firmware != DEMO_FIRMWARE_NAME
                        && icon_button(ui, Icon::Chip, "Demo", false, p)
                            .on_hover_text("Install the PicoDucky demo (pico-sdk + TinyUSB): rainbow LED, and the button types \"Hello from PicoDucky!\"")
                            .clicked()
                    {
                        self.emu.send(Cmd::LoadDemoFirmware);
                    }
                });
                });
            });
            card(p).show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.set_min_height(130.0);
                caption(ui, "Getting code onto it", p);
                ui.add_space(2.0);
                let attached = matches!(v.phase, UsbPhase::Attached(_));
                let has_drive = self.os_devices.iter().any(|d| d.kind == "Disk")
                    || v.desc.as_ref().is_some_and(|d| d.interfaces().iter().any(|i| i.class == 8));
                let text = if v.kind == "CircuitPython" {
                    if attached && has_drive {
                        "Copy code.py and lib/ onto the CIRCUITPY drive on your computer (it reloads like the real board), or use Copy files… / Examples."
                    } else {
                        "Plug into PC to get a real CIRCUITPY drive, or use Copy files… / Examples to put code on it directly."
                    }
                } else {
                    "Build your project for the Pico 2 (RP2350) and flash the .uf2 here. USB, LEDs and the button behave like the real hardware."
                };
                ui.label(RichText::new(text).size(12.5).color(p.text2));
                ui.add_space(6.0);
                if v.kind == "CircuitPython" {
                    ui.horizontal(|ui| {
                        if icon_button(ui, Icon::Download, "Copy files…", false, p)
                            .on_hover_text("Write a project folder (code.py, lib/…) or a file straight onto CIRCUITPY, then restart the board. You can also drop files on the window.")
                            .clicked()
                            && let Some(path) = self.picker.request_project()
                        {
                            self.emu.send(Cmd::CopyToCircuitPy(vec![path]));
                        }
                        ui.menu_button(RichText::new("Examples…").size(13.0), |ui| {
                            ui.set_min_width(330.0);
                            for ex in crate::examples::list() {
                                let r = ui.button(RichText::new(&ex.title).font(semibold(13.0))).on_hover_text(&ex.summary);
                                if r.clicked() {
                                    self.emu.send(Cmd::CopyFilesToCircuitPy(ex.title.clone(), crate::examples::files(&ex.id)));
                                    ui.close();
                                }
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
                ui.horizontal_wrapped(|ui| {
                    chip(ui, "GP11 button", p.text2, p.control);
                    chip(ui, "LED1 GP12–14", p.text2, p.control);
                    chip(ui, "LED0 GP19–21", p.text2, p.control);
                    chip(ui, "LEDs active-low", p.text2, p.control);
                });
                });
            });
        });
    }

    fn inspector(&mut self, ui: &mut Ui, p: &Pal, v: &View) {
        segmented(ui, &mut self.tab, &["USB", "Serial", "Pins", "Log"], p);
        ui.add_space(12.0);
        match self.tab {
            0 => self.usb_tab(ui, p, v),
            1 => self.serial_tab(ui, p, v),
            2 => pins_tab(ui, p, v),
            _ => log_tab(ui, p, v),
        }
    }

    fn usb_tab(&mut self, ui: &mut Ui, p: &Pal, v: &View) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let att = self.attacher.status();
            let (title, body, col) = match &v.phase {
                UsbPhase::Unplugged => (
                    "Not plugged in",
                    "Turn on Plug into PC and the board shows up on this computer as a real USB device — keyboard, serial port, drive, camera… whatever the firmware implements.".to_string(),
                    p.text3,
                ),
                UsbPhase::WaitingForDevice => ("Waiting for USB", "The firmware hasn't enabled its USB controller yet.".into(), p.orange),
                UsbPhase::Probing => ("Starting USB", "Reading the device's descriptors…".into(), p.orange),
                UsbPhase::ReadyToAttach => (
                    "Connecting",
                    match &att {
                        AttachStatus::Unsupported(why) => why.clone(),
                        AttachStatus::Working(w) => format!("{w}…"),
                        _ => "Handing the device to the operating system…".into(),
                    },
                    p.orange,
                ),
                UsbPhase::Attached(_) => (
                    "Connected to this PC",
                    "The operating system is talking to the board directly. Keystrokes, files and video go to your real apps.".into(),
                    p.green,
                ),
                UsbPhase::Error(e) => ("USB error", e.clone(), p.red),
            };
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 18.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 5.0, col);
                    ui.label(RichText::new(title).font(semibold(15.0)).color(p.text));
                });
                ui.label(RichText::new(body).size(12.5).color(p.text2));
                if let Some(e) = &self.attach_error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("Attach failed: {e}")).size(12.0).color(p.red));
                }
                if v.connect && self.is_wsl {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Running inside WSL: the board attaches to WSL's Linux kernel. To type into Windows apps, run the Windows build of the emulator.")
                            .size(11.5)
                            .color(p.orange),
                    );
                }
            });
            ui.add_space(10.0);

            if let Some(d) = &v.desc {
                card(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    caption(ui, "Device", p);
                    ui.label(
                        RichText::new(if d.product.is_empty() { "USB device" } else { &d.product })
                            .font(semibold(15.0))
                            .color(p.text),
                    );
                    if !d.manufacturer.is_empty() {
                        ui.label(RichText::new(&d.manufacturer).size(12.0).color(p.text2));
                    }
                    ui.add_space(4.0);
                    kv(ui, "VID:PID", RichText::new(format!("{:04x}:{:04x}", d.vid(), d.pid())).monospace(), p);
                    kv(ui, "Speed", "Full speed (12 Mbit/s)", p);
                    if !d.serial.is_empty() {
                        kv(ui, "Serial", RichText::new(&d.serial).monospace(), p);
                    }
                    ui.add_space(6.0);
                    caption(ui, "Interfaces", p);
                    for i in d.interfaces() {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 16.0), egui::Sense::hover());
                            ui.painter().rect_filled(
                                egui::Rect::from_center_size(r.center(), vec2(10.0, 10.0)),
                                3,
                                class_color(i.class, p),
                            );
                            ui.label(RichText::new(class_name(i.class, i.subclass, i.protocol)).color(p.text));
                            ui.label(RichText::new(format!("#{}", i.number)).size(11.0).color(p.text3));
                        });
                    }
                });
                ui.add_space(10.0);
            }

            if !self.os_devices.is_empty() {
                card(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    caption(ui, "On this computer", p);
                    for d in &self.os_devices {
                        ui.horizontal(|ui| {
                            ui.add_sized([86.0, 18.0], egui::Label::new(RichText::new(d.kind).size(12.0).color(p.text2)));
                            ui.label(RichText::new(&d.path).monospace().color(p.text));
                        });
                        if !d.detail.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(94.0);
                                ui.label(RichText::new(&d.detail).size(11.0).color(p.text3));
                            });
                        }
                    }
                });
                ui.add_space(10.0);
            }

            if v.connect && v.stats.urbs > 0 {
                card(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    caption(ui, "Traffic", p);
                    kv(ui, "Transfers", v.stats.urbs.to_string(), p);
                    kv(ui, "To PC", human_bytes(v.stats.bytes_in), p);
                    kv(ui, "From PC", human_bytes(v.stats.bytes_out), p);
                    kv(ui, "Stalls", v.stats.stalls.to_string(), p);
                });
            }
            if let AttachStatus::Unsupported(why) = &att {
                ui.add_space(10.0);
                card(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    caption(ui, "Setup needed", p);
                    ui.label(RichText::new(why).size(12.5).color(p.text));
                    #[cfg(windows)]
                    ui.hyperlink_to("Download usbip-win2", "https://github.com/vadimgrn/usbip-win2/releases");
                });
            }
        });
    }

    fn serial_tab(&mut self, ui: &mut Ui, p: &Pal, v: &View) {
        let live = matches!(v.phase, UsbPhase::Attached(_));
        ui.horizontal(|ui| {
            let (col, text) = if self.serial.connected() {
                (
                    p.green,
                    format!(
                        "Connected to {}",
                        self.serial.port.clone().unwrap_or_default()
                    ),
                )
            } else if live {
                (p.orange, "Looking for the board's serial port…".into())
            } else {
                (p.text3, "Not connected".into())
            };
            status_dot(ui, col, text, p);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Clear").clicked() {
                    self.serial.text.clear();
                }
            });
        });
        ui.add_space(6.0);
        if !live {
            ui.label(
                RichText::new("This console opens the serial port your computer created for the board (e.g. /dev/ttyACM0 or COM5). Plug the board in first; firmware that has a USB serial port (CircuitPython, MicroPython, cdc examples) will show up here.")
                    .size(12.0)
                    .color(p.text2),
            );
        }
        if let Some(e) = &self.serial.error {
            ui.label(RichText::new(e).size(12.0).color(p.red));
        }
        let input_h = 64.0;
        let h = (ui.available_height() - input_h).max(120.0);
        Frame::new()
            .fill(if p.dark {
                Color32::from_rgb(0x17, 0x17, 0x19)
            } else {
                Color32::WHITE
            })
            .stroke(Stroke::new(1.0, p.card_border))
            .corner_radius(10)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .max_height(h)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&self.serial.text)
                                    .font(FontId::monospace(12.0))
                                    .color(p.text),
                            )
                            .wrap(),
                        );
                    });
            });
        ui.add_space(6.0);
        let enabled = self.serial.connected();
        ui.add_enabled_ui(enabled, |ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.serial.input)
                    .font(FontId::monospace(12.5))
                    .hint_text("Type and press Enter (Up/Down for history)")
                    .desired_width(f32::INFINITY),
            );
            if resp.has_focus() {
                if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    self.serial.history_step(true);
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    self.serial.history_step(false);
                }
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.serial.submit_line();
                resp.request_focus();
            }
            ui.horizontal(|ui| {
                if ui
                    .small_button("Ctrl-C")
                    .on_hover_text("Interrupt (KeyboardInterrupt / enter REPL)")
                    .clicked()
                {
                    self.serial.send(&[3]);
                }
                if ui
                    .small_button("Ctrl-D")
                    .on_hover_text("Soft reload")
                    .clicked()
                {
                    self.serial.send(&[4]);
                }
                if ui.small_button("Enter").clicked() {
                    self.serial.send(b"\r\n");
                }
            });
        });
    }

    fn password_sheet(&mut self, ctx: &egui::Context, p: &Pal) {
        if !self.pw.open {
            return;
        }
        let mut submit = false;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("pw")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.horizontal(|ui| {
                app_icon(ui, 40.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new("Plug the PicoDucky into this computer").font(semibold(15.0)).color(p.text));
                    ui.label(
                        RichText::new("Linux needs administrator rights once per session to attach a USB/IP device (it loads the vhci-hcd module). Enter your password for sudo.")
                            .size(12.0)
                            .color(p.text2),
                    );
                });
            });
            ui.add_space(12.0);
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.pw.text)
                    .password(true)
                    .hint_text("Password")
                    .desired_width(f32::INFINITY)
                    .interactive(!self.pw.waiting),
            );
            if !self.pw.waiting && !resp.has_focus() && self.pw.text.is_empty() {
                resp.request_focus();
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit = true;
            }
            if let Some(e) = &self.pw.error {
                ui.label(RichText::new(e).size(12.0).color(p.red));
            }
            if self.pw.waiting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Starting the USB helper…").size(12.0).color(p.text2));
                });
            }
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.pw.waiting && button(ui, "Allow", true, p).clicked() {
                    submit = true;
                }
                if button(ui, "Cancel", false, p).clicked() {
                    cancel = true;
                }
            });
        });
        if submit && !self.pw.waiting && !self.pw.text.is_empty() {
            self.pw.error = None;
            let pw = std::mem::take(&mut self.pw.text);
            match self.attacher.start_helper(Some(&pw)) {
                Ok(()) => self.pw.waiting = true,
                Err(e) => self.pw.error = Some(e.to_string()),
            }
        }
        if cancel {
            self.attacher.stop();
            self.pw = PasswordSheet::default();
            self.emu.send(Cmd::Connect(false));
        }
    }

    fn erase_sheet(&mut self, ctx: &egui::Context, p: &Pal) {
        if !self.confirm_erase {
            return;
        }
        egui::Modal::new(egui::Id::unique("erase")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new("Erase the whole flash?").font(semibold(15.0)).color(p.text));
            ui.label(
                RichText::new("Like flash_nuke.uf2: wipes the CIRCUITPY drive and all saved data, then reinstalls the current firmware.")
                    .size(12.5)
                    .color(p.text2),
            );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "Erase", true, p).clicked() {
                    self.emu.send(Cmd::EraseFlash);
                    self.confirm_erase = false;
                }
                if button(ui, "Cancel", false, p).clicked() {
                    self.confirm_erase = false;
                }
            });
        });
    }
}

fn pins_tab(ui: &mut Ui, p: &Pal, v: &View) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            card(p)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (pin, d) in v.pins.iter().enumerate() {
                        let label = pin_label(pin as u32);
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [44.0, 22.0],
                                egui::Label::new(
                                    RichText::new(format!("GP{pin}")).monospace().color(p.text),
                                ),
                            );
                            ui.add_sized(
                                [92.0, 22.0],
                                egui::Label::new(
                                    RichText::new(label).size(12.0).color(if label.is_empty() {
                                        p.text3
                                    } else {
                                        p.text2
                                    }),
                                ),
                            );
                            match d {
                                PinDrive::Floating => {
                                    chip(ui, "input / off", p.text3, p.control);
                                }
                                PinDrive::Digital(h) => {
                                    if *h {
                                        chip(ui, "HIGH", Color32::WHITE, p.accent);
                                    } else {
                                        chip(ui, "LOW", p.text, p.control_hover);
                                    }
                                }
                                PinDrive::Pwm(f) => {
                                    chip(
                                        ui,
                                        &format!("PWM {:.0}%", f * 100.0),
                                        Color32::WHITE,
                                        p.orange,
                                    );
                                }
                            }
                        });
                        if pin < v.pins.len() - 1 {
                            ui.add(egui::Separator::default().spacing(2.0));
                        }
                    }
                    if v.pins.is_empty() {
                        ui.label(RichText::new("No firmware running").color(p.text3));
                    }
                });
        });
}

fn log_tab(ui: &mut Ui, p: &Pal, v: &View) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            let start = v.log.first().map(|l| l.0);
            for (at, kind, text) in &v.log {
                let col = match kind {
                    LogKind::Info => p.text,
                    LogKind::Usb => p.accent,
                    LogKind::Warn => p.orange,
                    LogKind::Error => p.red,
                };
                let t = start.map_or(0.0, |s| at.duration_since(s).as_secs_f32());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{t:7.2}s"))
                            .monospace()
                            .size(11.0)
                            .color(p.text3),
                    );
                    ui.label(RichText::new(text).size(12.0).color(col));
                });
            }
        });
}

fn overlay(ui: &mut Ui, r: egui::Rect, p: &Pal, title: &str, body: &str, col: Color32) {
    let c = r.center();
    let w = 380.0_f32.min(r.width() - 40.0);
    let rect = egui::Rect::from_center_size(c, vec2(w, 78.0));
    let painter = ui.painter();
    painter.rect(
        rect,
        12,
        p.card,
        Stroke::new(1.0, col),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center_top() + vec2(0.0, 22.0),
        egui::Align2::CENTER_CENTER,
        title,
        semibold(15.0),
        col,
    );
    let galley = ui.fonts_mut(|f| {
        f.layout(
            body.to_string(),
            FontId::proportional(12.0),
            p.text2,
            w - 30.0,
        )
    });
    let pos = rect.center_top() + vec2(-galley.size().x / 2.0, 38.0);
    ui.painter().galley(pos, galley, p.text2);
}

fn phase_badge(phase: &UsbPhase, att: &AttachStatus, p: &Pal) -> (Color32, String) {
    match phase {
        UsbPhase::Unplugged => (p.text3, "Unplugged".into()),
        UsbPhase::WaitingForDevice | UsbPhase::Probing => (p.orange, "Starting USB…".into()),
        UsbPhase::ReadyToAttach => match att {
            AttachStatus::Unsupported(_) => (p.red, "Setup needed".into()),
            _ => (p.orange, "Connecting…".into()),
        },
        UsbPhase::Attached(_) => (p.green, "Connected".into()),
        UsbPhase::Error(_) => (p.red, "USB error".into()),
    }
}

fn class_color(class: u8, p: &Pal) -> Color32 {
    match class {
        3 => p.accent,                            // HID
        2 | 0x0A => p.green,                      // serial
        8 => p.orange,                            // storage
        0x0E => p.red,                            // video
        1 => Color32::from_rgb(0xAF, 0x52, 0xDE), // audio / MIDI
        _ => p.text3,
    }
}

fn human_bytes(b: u64) -> String {
    if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / f64::from(1u32 << 20))
    } else if b >= 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

/// The app's duck mark, drawn with shapes so it works in any theme.
pub fn app_icon(ui: &mut Ui, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        r,
        egui::CornerRadius::same((size * 0.24) as u8),
        Color32::from_rgb(0x2F, 0x6B, 0x52),
    );
    let c = r.center();
    let s = size / 30.0;
    let yellow = Color32::from_rgb(0xFF, 0xD2, 0x3F);
    painter.circle_filled(c + vec2(-2.0 * s, 4.0 * s), 8.5 * s, yellow);
    painter.circle_filled(c + vec2(3.5 * s, -4.5 * s), 5.5 * s, yellow);
    painter.add(egui::Shape::convex_polygon(
        vec![
            c + vec2(8.0 * s, -5.5 * s),
            c + vec2(13.0 * s, -3.5 * s),
            c + vec2(8.0 * s, -2.0 * s),
        ],
        Color32::from_rgb(0xFF, 0x8A, 0x1F),
        Stroke::NONE,
    ));
    painter.circle_filled(
        c + vec2(4.8 * s, -5.6 * s),
        1.1 * s,
        Color32::from_rgb(0x1D, 0x1D, 0x1F),
    );
}
