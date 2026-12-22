#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! PicoDucky emulator: runs real RP2350 firmware and plugs the board into this
//! computer as a real USB device (USB/IP).

mod app;
mod board_view;
mod examples;
mod picker;
mod serial;
mod theme;
mod widgets;

use std::path::PathBuf;

use pd_emu::{Cmd, Emulator};

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    // Privileged helper mode (started through sudo by the app itself).
    if args.iter().any(|a| a == "--usbip-helper") {
        std::process::exit(pd_emu::attach::run_helper());
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "PicoDucky emulator {}\n\nUsage: picoducky-emu [firmware.uf2] [--connect] [--example NAME] [--copy PATH] [--data DIR]\n\n  firmware.uf2   flash this image on start (any RP2350 .uf2 / .elf)\n  --connect      plug the board into this computer right away\n  --example NAME install a bundled CircuitPython example (e.g. button_notepad)\n  --copy PATH    copy a folder/file onto CIRCUITPY (CircuitPython)\n  --data DIR     where the flash image is kept (default {})",
            env!("CARGO_PKG_VERSION"),
            pd_emu::runner::default_data_dir().display()
        );
        return Ok(());
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    // WSLg's Wayland compositor lacks cursor shapes and file drag-and-drop;
    // its X server has both.
    if pd_emu::hostinfo::is_wsl()
        && std::env::var_os("DISPLAY").is_some()
        && std::env::var_os("PICODUCKY_WAYLAND").is_none()
        && has_x11_keyboard_lib()
    {
        // SAFETY: called before any other thread is started.
        unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
    }

    let mut data_dir = pd_emu::runner::default_data_dir();
    let mut firmware: Option<PathBuf> = None;
    let connect = args.iter().any(|a| a == "--connect");
    let mut copy: Option<PathBuf> = None;
    let mut example: Option<String> = None;
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        if a == "--data" {
            if let Some(d) = it.next() {
                data_dir = PathBuf::from(d);
            }
        } else if a == "--copy" {
            copy = it.next().map(PathBuf::from);
        } else if a == "--example" {
            example = it.next().cloned();
        } else if !a.starts_with('-') {
            firmware = Some(PathBuf::from(a));
        }
    }

    let emu = match Emulator::start(data_dir) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("picoducky-emu: {e:#}");
            std::process::exit(1);
        }
    };
    if let Some(fw) = firmware {
        emu.send(Cmd::LoadFirmware(fw));
    }
    if let Some(name) = example {
        match examples::list()
            .into_iter()
            .find(|e| e.id == name || e.id.ends_with(&name))
        {
            Some(ex) => emu.send(Cmd::CopyFilesToCircuitPy(
                ex.title.clone(),
                examples::files(&ex.id),
            )),
            None => eprintln!("picoducky-emu: no example named {name}"),
        }
    }
    if let Some(path) = copy {
        emu.send(Cmd::CopyToCircuitPy(vec![path]));
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PicoDucky Emulator")
            .with_app_id("picoducky-emu")
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([1040.0, 660.0])
            .with_drag_and_drop(true)
            .with_icon(icon()),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "PicoDucky Emulator",
        options,
        Box::new(move |cc| Ok(Box::new(app::PicoApp::new(cc, emu, connect)))),
    )
}

/// 64x64 window icon: yellow duck on a PCB-green rounded square.
fn icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    let inside_round = |x: f32, y: f32| {
        let r = 14.0;
        let cx = x.clamp(r, n as f32 - r);
        let cy = y.clamp(r, n as f32 - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    };
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let i = (y * n + x) * 4;
            let mut c = [0u8, 0, 0, 0];
            if inside_round(fx, fy) {
                c = [0x2F, 0x6B, 0x52, 255];
            }
            let d = |cx: f32, cy: f32| ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            if d(28.0, 40.0) < 17.0 || d(39.0, 22.0) < 11.0 {
                c = [0xFF, 0xD2, 0x3F, 255];
            }
            if fx > 46.0 && fx < 57.0 && (fy - 22.0).abs() < (57.0 - fx) * 0.32 {
                c = [0xFF, 0x8A, 0x1F, 255];
            }
            if d(41.5, 20.0) < 2.3 {
                c = [0x1D, 0x1D, 0x1F, 255];
            }
            rgba[i..i + 4].copy_from_slice(&c);
        }
    }
    egui::IconData {
        rgba,
        width: n as u32,
        height: n as u32,
    }
}

/// winit's X11 backend needs libxkbcommon-x11 at runtime.
fn has_x11_keyboard_lib() -> bool {
    [
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib64",
        "/usr/lib",
        "/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
    ]
    .iter()
    .any(|d| {
        std::path::Path::new(d)
            .join("libxkbcommon-x11.so.0")
            .exists()
    })
}
