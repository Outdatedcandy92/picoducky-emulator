use rp2350_cli::run::{CoreThreadOptions, Machine, MachineOptions};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = std::fs::read(&a[1]).unwrap();
    let steps: u64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(400_000_000);
    let opts = MachineOptions { max_cycles: u64::MAX, ..MachineOptions::default() };
    let mut m = Machine::new_with_flash_image(&fw, &opts, CoreThreadOptions::default(), Some(&vec![0xFF; 16 << 20])).unwrap();
    m.set_sleep_fast_forward(true);
    let g0 = rp2350_core::flash::content_generation();
    let mut done = 0;
    while done < steps {
        m.run_cycles(1_000_000);
        done += 1_000_000;
        for n in m.take_notices() { println!("notice @{}: {n}", m.steps()); }
        if done % 50_000_000 == 0 { println!("@{}M pc={:#x} us={} usb_visible={}", done/1_000_000, m.pc(), m.time_us(), m.usb().device_visible()); }
        if let Some(h) = m.halt_reason() { println!("halt: {h}"); break; }
    }
    println!("traps: {:?}", m.traps().iter().take(40).collect::<Vec<_>>());
    println!("uart: {}", String::from_utf8_lossy(&m.take_uart_output()));
    println!("flash generation delta {}", rp2350_core::flash::content_generation() - g0);
    let f = m.flash_handle.read(0x1000_0000, 16 << 20).unwrap();
    // find non-FF regions beyond firmware
    let mut i = 0x10_0000; let mut regions = vec![];
    while i < f.len() { if f[i..i+4096].iter().any(|&b| b != 0xFF) { regions.push(i); } i += 4096; }
    println!("non-erased 4K sectors >=1MB: {} first {:x?}", regions.len(), regions.iter().take(10).collect::<Vec<_>>());
    for r in regions.iter().take(4) { let sec = &f[*r..*r+4096]; let nz = sec.iter().rposition(|&b| b != 0xFF).unwrap_or(0); println!("sector {r:#x}: last non-FF byte at {nz:#x}; head {:02x?}", &sec[..64]); }
    std::fs::write("/tmp/claude-1000/s/429231182077/scratchpad/cpflash.bin", &f).unwrap();
    println!("regs {:08x?}", m.registers());
    let code = m.read_block(0x2000_0100, 0x100);
    std::fs::write("/tmp/claude-1000/s/429231182077/scratchpad/ram100.bin", &code).unwrap();
    for (s, pc, op) in m.recent_steps().iter().rev().take(16).rev() { println!("  {s} {pc:#010x} {op:#06x}"); }
    println!("steps {} us {}", m.steps(), m.time_us());
}
