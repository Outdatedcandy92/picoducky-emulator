use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn repl(serial: &mut dyn serialport::SerialPort, command: &str, marker: &[u8]) {
    serial.write_all(command.as_bytes()).unwrap();
    serial.write_all(b"\r").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut response = Vec::new();
    while Instant::now() < deadline {
        let mut buf = [0; 1024];
        match serial.read(&mut buf) {
            Ok(n) => response.extend_from_slice(&buf[..n]),
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(error) => panic!("REPL: {error}"),
        }
        if response.windows(marker.len()).any(|w| w == marker) {
            return;
        }
    }
    panic!(
        "REPL command failed: {}",
        String::from_utf8_lossy(&response)
    );
}

pub fn mass_storage(serial: &mut dyn serialport::SerialPort) {
    repl(
        serial,
        "import supervisor; supervisor.runtime.autoreload = False; print('MSC_' + 'READY')",
        b"\r\nMSC_READY\r\n",
    );
    let mount = Path::new("/Volumes/CIRCUITPY");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !mount.join("boot_out.txt").is_file() {
        assert!(Instant::now() < deadline, "CIRCUITPY did not mount");
        std::thread::sleep(Duration::from_millis(100));
    }
    let payload: Vec<u8> = (0..256).cycle().take(8192).map(|n| n as u8).collect();
    let file = mount.join("usbtest.bin");
    let mut output = std::fs::File::create(&file).unwrap();
    output.write_all(&payload).unwrap();
    output.sync_all().unwrap();
    drop(output);
    assert_eq!(std::fs::read(&file).unwrap(), payload);
    let unmount = Command::new("/usr/sbin/diskutil")
        .arg("unmount")
        .arg(mount)
        .output()
        .unwrap();
    assert!(
        unmount.status.success(),
        "unmount: {} {}",
        String::from_utf8_lossy(&unmount.stdout),
        String::from_utf8_lossy(&unmount.stderr)
    );
    // Reading through the firmware after unmount excludes a host-cache-only success.
    repl(
        serial,
        "f = open('/usbtest.bin', 'rb'); ok = f.read() == bytes(range(256)) * 32; f.close(); assert ok; print('MSC_' + 'VERIFIED')",
        b"\r\nMSC_VERIFIED\r\n",
    );
    println!("MSC: macOS wrote/read 8192 bytes; firmware verified every byte after unmount");
}

struct Probe(Child);

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn hid(serial: &mut dyn serialport::SerialPort, data: &Path) {
    let executable = data.join("hid-probe");
    let compile = Command::new("/usr/bin/swiftc")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/macos_usb/hid.swift"))
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "Swift: {}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let log_path = data.join("hid.log");
    let log = std::fs::File::create(&log_path).unwrap();
    let mut probe = Probe(
        Command::new(executable)
            .stdout(log)
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let log = std::fs::read_to_string(&log_path).unwrap();
        if log.contains("READY") {
            break;
        }
        assert!(
            probe.0.try_wait().unwrap().is_none(),
            "HID probe exited: {log}"
        );
        assert!(Instant::now() < deadline, "HID probe not ready: {log}");
        std::thread::sleep(Duration::from_millis(50));
    }
    repl(
        serial,
        "import usb_hid, time; m = next(d for d in usb_hid.devices if d.usage_page == 1 and d.usage == 2); m.send_report(bytes([0, 20, 0, 0])); time.sleep(0.1); m.send_report(bytes([0, 236, 0, 0])); print('HID_' + 'SENT')",
        b"\r\nHID_SENT\r\n",
    );
    loop {
        if let Some(status) = probe.0.try_wait().unwrap() {
            let log = std::fs::read_to_string(&log_path).unwrap();
            assert!(
                status.success() && log.contains("HID_VERIFIED"),
                "HID: {log}"
            );
            println!("HID: focused AppKit window received mouse moves right then left");
            return;
        }
        assert!(
            Instant::now() < deadline,
            "HID probe timed out: {}",
            std::fs::read_to_string(&log_path).unwrap()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}
