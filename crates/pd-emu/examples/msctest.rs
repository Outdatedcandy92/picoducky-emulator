//! Reproduce a USB mass-storage READ(10) against CircuitPython without a kernel.
use pd_emu::usbdev::{DeviceDescriptors, UsbEngine};
use pd_emu::usbip::Submit;
use rp2350_cli::run::{CoreThreadOptions, Machine, MachineOptions};

fn sub(seq: u32, ep: u8, dir_in: bool, len: usize, setup: [u8; 8], out: Vec<u8>) -> Submit {
    Submit { seqnum: seq, devid: 0, dir_in, ep, flags: 0, length: len, start_frame: 0, interval: 0, setup, out_data: out, iso: vec![] }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = std::fs::read(&a[1]).unwrap();
    let flash = std::fs::read(&a[2]).unwrap();
    let blocks: u32 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(1);
    let opts = MachineOptions { max_cycles: u64::MAX, ..MachineOptions::default() };
    let mut m = Machine::new_with_flash_image(&fw, &opts, CoreThreadOptions::default(), Some(&flash)).unwrap();
    m.set_sleep_fast_forward(true);
    while !m.usb().device_visible() { m.run_cycles(100_000); }
    println!("visible at {} us", m.time_us());
    let ctrl = m.usb().clone();
    ctrl.host_attach(); ctrl.host_bus_reset();
    m.run_cycles(3_000_000);
    let mut eng = UsbEngine::new();
    eng.set_descriptors(&DeviceDescriptors::default());
    let mut queue: Vec<Submit> = vec![
        sub(1, 0, true, 18, [0x80, 6, 0, 1, 0, 0, 18, 0], vec![]),
        sub(2, 0, false, 0, [0, 9, 1, 0, 0, 0, 0, 0], vec![]),
    ];
    let mut cbw = vec![0x55, 0x53, 0x42, 0x43, 7, 0, 0, 0];
    cbw.extend_from_slice(&(512 * blocks).to_le_bytes());
    cbw.extend_from_slice(&[0x80, 0, 10, 0x28, 0, 0, 0, 0, 0, 0, (blocks >> 8) as u8, blocks as u8, 0]);
    cbw.resize(31, 0);
    queue.push(sub(3, 3, false, 31, [0; 8], cbw));
    queue.push(sub(4, 3, true, 512 * blocks as usize, [0; 8], vec![]));
    queue.push(sub(5, 3, true, 13, [0; 8], vec![]));
    let mut frame_us = 0;
    for urb in queue {
        let seq = urb.seqnum;
        eng.submit(urb);
        let start = m.time_us();
        loop {
            m.run_cycles(3000);
            if m.time_us() >= frame_us { frame_us = m.time_us() + 1000; eng.start_of_frame(&ctrl); }
            let mut p = false;
            let done = eng.service(&ctrl, &mut p);
            if let Some(c) = done.iter().find(|c| c.seqnum == seq) {
                println!("#{seq} status={} in={}B ({} us) head={:02x?}", c.status, c.data.len(), m.time_us() - start, &c.data[..c.data.len().min(16)]);
                break;
            }
            if m.time_us() - start > 2_000_000 {
                let (b, s) = ctrl.with_core(|core| (core.read_dpram_u32(0x80 + 3 * 8), core.read_reg(0x58)));
                let epc = ctrl.with_core(|core| core.read_dpram_u32(0x08 + 2 * 8));
                println!("#{seq} STUCK: ep3in buf_ctrl={b:#010x} ep_ctrl={epc:#010x} buff_status={s:#x} pc={:#x}", m.pc());
                return;
            }
        }
    }
}
