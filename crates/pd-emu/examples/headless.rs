//! Headless driver used for testing: boots a firmware, plugs it in and
//! (optionally) attaches it to this Linux machine.
use std::time::{Duration, Instant};

use pd_emu::attach::{AttachStatus, Attacher};
use pd_emu::{Cmd, Emulator, UsbPhase};

fn main() {
    if std::env::args().any(|a| a == "--usbip-helper") {
        std::process::exit(pd_emu::attach::run_helper());
    }
    let args: Vec<String> = std::env::args().collect();
    let fw = args.get(1).cloned();
    let attach = args.iter().any(|a| a == "--attach");
    let secs: u64 = args.iter().find_map(|a| a.strip_prefix("--secs=")).and_then(|s| s.parse().ok()).unwrap_or(20);
    let data = std::env::temp_dir().join(format!("pd-headless-{}", std::process::id()));
    let data = args.iter().find_map(|a| a.strip_prefix("--data=")).map(Into::into).unwrap_or(data);
    let emu = Emulator::start(data).expect("start");
    if let Some(fw) = fw.filter(|f| !f.starts_with("--")) {
        emu.send(Cmd::LoadFirmware(fw.into()));
    }
    emu.send(Cmd::Connect(true));
    let mut attacher = Attacher::new();
    let start = Instant::now();
    let mut shown = 0;
    let mut uart_shown = 0;
    let mut last_status = String::new();
    let press_at: Option<f32> = args.iter().find_map(|a| a.strip_prefix("--press-at=")).and_then(|s| s.parse().ok());
    let mut pressed = false;
    let mut released = false;
    let mut next_led = 0.0f32;
    let copy_at: Option<(f32, String)> = args.iter().find_map(|a| a.strip_prefix("--copy=")).map(|p| {
        let (path, at) = p.rsplit_once('@').map_or((p.to_string(), 3.0), |(a, b)| (a.to_string(), b.parse().unwrap_or(3.0)));
        (at, path)
    });
    let mut copied = false;
    while start.elapsed() < Duration::from_secs(secs) {
        std::thread::sleep(Duration::from_millis(100));
        let (phase, generation, port) = {
            let s = emu.shared.lock();
            for l in s.log.iter().skip(shown) {
                println!("[{:6.2}] {:?}: {}", start.elapsed().as_secs_f32(), l.kind, l.text);
            }
            shown = s.log.len();
            if s.uart.len() > uart_shown {
                print!("{}", String::from_utf8_lossy(&s.uart[uart_shown..]));
                uart_shown = s.uart.len();
            }
            (s.usb_phase.clone(), s.export_generation, s.usbip_port)
        };
        let t = start.elapsed().as_secs_f32();
        if let Some((at, path)) = &copy_at {
            if t >= *at && !copied {
                copied = true;
                println!("[{t:6.2}] >>> copy {path} to CIRCUITPY");
                emu.send(Cmd::CopyToCircuitPy(vec![path.into()]));
            }
        }
        if let Some(at) = press_at {
            if t >= at && !pressed { pressed = true; emu.send(Cmd::Button(true)); println!("[{t:6.2}] >>> button down"); }
            if t >= at + 0.3 && !released { released = true; emu.send(Cmd::Button(false)); println!("[{t:6.2}] >>> button up"); }
        }
        if t >= next_led {
            next_led = t + 1.0;
            let s = emu.shared.lock();
            let f = |v: [f32; 3]| format!("({:.2},{:.2},{:.2})", v[0], v[1], v[2]);
            println!("[{t:6.2}] LED1={} LED0={} speed={:.2}", f(s.leds[0]), f(s.leds[1]), s.speed);
        }
        let status = format!("{:?} {:?}", phase, attacher.status());
        if status != last_status {
            let s = emu.shared.lock();
            println!("[{:6.2}] status: {status} speed={:.2} mips={:.1} leds={:?}", start.elapsed().as_secs_f32(), s.speed, s.mips, s.leds);
            last_status = status;
        }
        if attach && phase == UsbPhase::ReadyToAttach && generation != attacher.last_generation {
            attacher.last_generation = generation;
            if !attacher.helper_running() {
                let pw = std::env::var("PD_PASSWORD").ok();
                attacher.start_helper(pw.as_deref()).expect("helper");
                std::thread::sleep(Duration::from_millis(800));
            }
            let _ = attacher.attach(port);
        }
        if let AttachStatus::Failed(e) = attacher.status() {
            println!("attach failed: {e}");
            attacher.set_status(AttachStatus::Idle);
        }
    }
    let s = emu.shared.lock();
    println!("final: phase={:?} speed={:.2} mips={:.1} leds={:?} stats={:?}", s.usb_phase, s.speed, s.mips, s.leds, s.usb_stats);
    drop(s);
    emu.send(Cmd::Shutdown);
    attacher.stop();
    std::thread::sleep(Duration::from_millis(300));
}
