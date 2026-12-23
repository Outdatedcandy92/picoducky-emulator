use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pd_emu::attach::Attacher;
use pd_emu::{Cmd, Emulator};

use super::TestBoard;

const CAMERA: &str = "VendorID_51966 ProductID_16416";

fn cameras() -> String {
    let output = Command::new("/usr/sbin/system_profiler")
        .arg("SPCameraDataType")
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
#[ignore = "Requires signed usbip.app; attaches a real bulk UVC camera to this Mac"]
fn bulk_uvc_camera_is_visible() {
    let _usb = super::lock_real_usb();
    assert!(
        !cameras().contains(CAMERA),
        "Disconnect other TinyUSB cameras first"
    );
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let data = std::env::temp_dir().join(format!("picoducky-macos-uvc-{stamp}"));
    let mut board = TestBoard {
        emu: Emulator::start(data).unwrap(),
        attacher: Attacher::new(),
    };
    let firmware = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/macos_usb/video_capture_bulk.uf2");
    board.emu.send(Cmd::LoadFirmware(firmware));
    board.emu.send(Cmd::Connect(true));
    let mut last_poll = Instant::now() - Duration::from_secs(1);
    let listing = board.wait_until_attached(|| {
        if last_poll.elapsed() < Duration::from_millis(500) {
            return None;
        }
        last_poll = Instant::now();
        let listing = cameras();
        listing.contains(CAMERA).then_some(listing)
    });
    println!("macOS lists the bulk UVC camera:\n{listing}");
}
