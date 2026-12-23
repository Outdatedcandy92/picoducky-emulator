#![cfg(target_os = "macos")]

use std::collections::HashSet;
use std::io::{Read, Write};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pd_emu::attach::{AttachStatus, Attacher};
use pd_emu::{Cmd, Emulator, UsbPhase};

#[path = "macos_usb/checks.rs"]
mod checks;
#[path = "macos_usb/uvc.rs"]
mod uvc;

static REAL_USB: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_real_usb() -> std::sync::MutexGuard<'static, ()> {
    REAL_USB
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct TestBoard {
    emu: Emulator,
    attacher: Attacher,
}

impl Drop for TestBoard {
    fn drop(&mut self) {
        self.emu.send(Cmd::Shutdown);
        self.attacher.stop();
    }
}

impl TestBoard {
    fn wait_for_attachment(&mut self, previous_ports: &HashSet<String>) -> String {
        self.wait_until_attached(|| {
            serialport::available_ports()
                .unwrap()
                .into_iter()
                .find(|port| {
                    !previous_ports.contains(&port.port_name)
                        && matches!(&port.port_type, serialport::SerialPortType::UsbPort(info)
                        if info.vid == 0x2e8a && info.pid == 0x000b)
                })
                .map(|port| port.port_name)
        })
    }

    fn wait_until_attached<T>(&mut self, mut found: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let (phase, generation, port) = {
                let state = self.emu.shared.lock();
                (
                    state.usb_phase.clone(),
                    state.export_generation,
                    state.usbip_port,
                )
            };
            if phase == UsbPhase::ReadyToAttach && generation != self.attacher.last_generation {
                self.attacher.attach(port).expect("start signed client");
                self.attacher.last_generation = generation;
            }
            if let AttachStatus::Failed(error) | AttachStatus::Unsupported(error) =
                self.attacher.status()
            {
                panic!("{error}");
            }
            if matches!(phase, UsbPhase::Attached(_))
                && let Some(result) = found()
            {
                return result;
            }
            assert!(
                Instant::now() < deadline,
                "USB enumeration timed out: {phase:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[test]
#[ignore = "Requires signed usbip.app; attaches real USB HID/CDC/storage to this Mac"]
fn signed_client_enumerates_and_reconnects() {
    let _usb = lock_real_usb();
    assert!(
        !std::path::Path::new("/Volumes/CIRCUITPY").exists(),
        "Eject existing CIRCUITPY drives before this test"
    );
    let previous_ports = serialport::available_ports()
        .unwrap()
        .into_iter()
        .map(|p| {
            assert!(
                !matches!(&p.port_type, serialport::SerialPortType::UsbPort(info)
                if info.vid == 0x2e8a && info.pid == 0x000b),
                "Disconnect other Pico 2 boards before this test"
            );
            p.port_name
        })
        .collect();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let data = std::env::temp_dir().join(format!("picoducky-macos-usb-{stamp}"));
    let mut board = TestBoard {
        emu: Emulator::start(data.clone()).unwrap(),
        attacher: Attacher::new(),
    };
    board.emu.send(Cmd::Connect(true));
    let port = board.wait_for_attachment(&previous_ports);
    println!("macOS enumerated CDC: {port}");
    let mut serial = serialport::new(&port, 115_200)
        .timeout(Duration::from_millis(100))
        .open()
        .unwrap();
    serial.write_data_terminal_ready(true).unwrap();
    serial.write_all(b"\x03\x03\r\x02").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut response = Vec::new();
    while Instant::now() < deadline && !response.windows(3).any(|w| w == b">>>") {
        let mut buf = [0; 1024];
        match serial.read(&mut buf) {
            Ok(n) => response.extend_from_slice(&buf[..n]),
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(error) => panic!("serial read: {error}"),
        }
    }
    assert!(
        response.windows(3).any(|w| w == b">>>"),
        "no CircuitPython REPL prompt"
    );
    println!("CircuitPython REPL responds over native macOS serial");
    checks::mass_storage(serial.as_mut());
    checks::hid(serial.as_mut(), &data);
    drop(serial);

    let registry = Command::new("/usr/sbin/ioreg")
        .args(["-r", "-n", "Pico 2", "-l", "-w", "0"])
        .output()
        .unwrap();
    assert!(registry.status.success());
    let registry = String::from_utf8_lossy(&registry.stdout);
    let drivers: Vec<_> = registry
        .lines()
        .filter(|line| line.contains("<class "))
        .collect();
    assert!(
        registry.contains("IOHIDInterface"),
        "macOS did not bind HID: {drivers:?}"
    );
    assert!(
        registry.contains("IOUSBMassStorageDriver"),
        "macOS did not bind mass storage"
    );
    println!("macOS bound HID and mass-storage drivers");

    let generation = board.attacher.last_generation;
    board.emu.send(Cmd::Reset);
    let deadline = Instant::now() + Duration::from_secs(10);
    while board.emu.shared.lock().export_generation == generation {
        assert!(
            Instant::now() < deadline,
            "reset did not export a fresh device"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    board.wait_for_attachment(&previous_ports);
    assert!(board.attacher.last_generation > generation);
    println!("Firmware reset reattached successfully");

    board.emu.send(Cmd::Connect(false));
    board.attacher.stop();
    let deadline = Instant::now() + Duration::from_secs(5);
    while board.emu.shared.lock().usb_phase != UsbPhase::Unplugged {
        assert!(Instant::now() < deadline, "unplug did not complete");
        std::thread::sleep(Duration::from_millis(50));
    }
    board.emu.send(Cmd::Connect(true));
    board.wait_for_attachment(&previous_ports);
    println!("Unplug and replug reattached successfully");
}
