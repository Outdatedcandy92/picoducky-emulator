use rp2350_cli::run::{CoreThreadOptions, Machine, MachineOptions};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = std::fs::read(&a[1]).unwrap();
    let mode: u32 = a[2].parse().unwrap();
    let opts = MachineOptions { max_cycles: u64::MAX, ..MachineOptions::default() };
    let flash = a.get(3).map(|under| {
        let u = std::fs::read(under).unwrap();
        let mut m = Machine::new_with_flash_image(&u, &opts, CoreThreadOptions::default(), Some(&vec![0xFF; 16 << 20])).unwrap();
        m.run_cycles(3_000_000);
        m.flash_handle.read(0x1000_0000, 16 << 20).unwrap()
    });
    let mut m = Machine::new_with_flash_image(&fw, &opts, CoreThreadOptions::default(), flash.as_deref()).unwrap();
    if mode & 8 != 0 { m.set_sleep_fast_forward(true); }
    let mut eng = pd_emu::usbdev::UsbEngine::new();
    let mut ticket = None;
    if mode & 16 != 0 { m.set_pad_pin(11, true); }
    for i in 0..20000u64 {
        m.run_cycles(3000);
        if mode & 32 != 0 { let _ = pd_emu::board::sample_all(&mut m); }
        if mode & 4 != 0 && m.usb().device_visible() {
            if ticket.is_none() && i > 50 {
                m.usb().host_attach(); m.usb().host_bus_reset();
                ticket = Some((i + 7, 0u32));
            }
            if let Some((at, t)) = ticket {
                if i == at { let t = eng.internal_control_in([0x80, 6, 0, 1, 0, 0, 18, 0]); ticket = Some((at, t)); }
                let ctrl = m.usb().clone();
                let mut pr = false; let _ = eng.service(&ctrl, &mut pr);
                if t != 0 { if let Some(c) = eng.take_internal(t) { println!("probe iter {i}: status {} data {:02x?}", c.status, c.data); ticket = Some((u64::MAX, 0)); } }
            }
        }
        if mode & 1 != 0 { let _ = pd_emu::board::sample_leds(&mut m); }
        if mode & 2 != 0 && i == 100 { m.usb().host_attach(); m.usb().host_bus_reset(); }
        if let Some(h) = m.halt_reason() {
            println!("halt at iter {i} steps {} pc {:#x}: {h}", m.steps(), m.pc());
            for (s, pc, op) in m.recent_steps().iter().rev().take(12).rev() { println!("  {s} {pc:#010x} {op:#06x}"); }
            println!("regs {:x?}", m.registers());
            return;
        }
    }
    println!("ok steps={} us={} visible={}", m.steps(), m.time_us(), m.usb().device_visible());
}
