//! Act as a USB host for a UVC camera firmware: negotiate, stream over
//! isochronous IN, and dump complete frames.
use pd_emu::usbdev::{DeviceDescriptors, UsbEngine, descriptors};
use pd_emu::usbip::{IsoDesc, Submit};
use rp2350_cli::run::{CoreThreadOptions, Machine, MachineOptions};

struct Host { m: Machine, eng: UsbEngine, seq: u32, next_sof: u64 }

impl Host {
    fn xfer(&mut self, mut s: Submit) -> pd_emu::usbip::Completion {
        self.seq += 1; s.seqnum = self.seq;
        let ctrl = self.m.usb().clone();
        self.eng.submit(s);
        let start = self.m.time_us();
        loop {
            self.m.run_cycles(3000);
            if self.m.time_us() >= self.next_sof { self.next_sof = self.m.time_us() + 1000; self.eng.start_of_frame(&ctrl); }
            let mut p = false;
            if let Some(c) = self.eng.service(&ctrl, &mut p).into_iter().find(|c| c.seqnum == self.seq) { return c; }
            assert!(self.m.time_us() - start < 30_000_000, "transfer timed out");
        }
    }
    fn ctrl_in(&mut self, setup: [u8; 8]) -> Vec<u8> {
        let len = u16::from_le_bytes([setup[6], setup[7]]) as usize;
        let c = self.xfer(Submit { seqnum: 0, devid: 0, dir_in: true, ep: 0, flags: 0, length: len, start_frame: 0, interval: 0, setup, out_data: vec![], iso: vec![] });
        assert_eq!(c.status, 0, "control IN {setup:02x?} failed"); c.data
    }
    fn ctrl_out(&mut self, setup: [u8; 8], data: Vec<u8>) {
        let c = self.xfer(Submit { seqnum: 0, devid: 0, dir_in: false, ep: 0, flags: 0, length: data.len(), start_frame: 0, interval: 0, setup, out_data: data, iso: vec![] });
        if c.status != 0 { println!("UART log:\n{}", String::from_utf8_lossy(&self.m.take_uart_output())); }
        assert_eq!(c.status, 0, "control OUT {setup:02x?} failed");
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = std::fs::read(&a[1]).unwrap();
    let out_dir = std::path::PathBuf::from(&a[2]);
    let opts = MachineOptions { max_cycles: u64::MAX, ..MachineOptions::default() };
    let flash = a.get(3).map(|f| std::fs::read(f).unwrap());
    let want_frames: usize = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(3);
    let mut m = Machine::new_with_flash_image(&fw, &opts, CoreThreadOptions::default(), flash.as_deref()).unwrap();
    m.set_sleep_fast_forward(true);
    while !m.usb().device_visible() { m.run_cycles(100_000); }
    println!("USB up at {:.2} emulated s", m.time_us() as f64 / 1e6);
    m.usb().host_attach(); m.usb().host_bus_reset();
    m.run_cycles(1_500_000);
    let mut h = Host { m, eng: UsbEngine::new(), seq: 0, next_sof: 0 };
    let dev = h.ctrl_in([0x80, 6, 0, 1, 0, 0, 18, 0]);
    let head = h.ctrl_in([0x80, 6, 0, 2, 0, 0, 9, 0]);
    let total = u16::from_le_bytes([head[2], head[3]]);
    let cfg = h.ctrl_in([0x80, 6, 0, 2, 0, 0, total as u8, (total >> 8) as u8]);
    let d = DeviceDescriptors { device: dev, config: cfg.clone(), ..Default::default() };
    h.eng.set_descriptors(&d);
    // Find the VideoStreaming interface alt setting with an iso IN endpoint.
    let (mut vs_if, mut alt, mut ep, mut mps, mut cur, mut bulk) = (0u8, 0u8, 0u8, 0usize, (0u8, 0u8, 0u8, 0u8), false);
    for desc in descriptors(&cfg) {
        if desc[1] == 4 { cur = (desc[2], desc[3], desc[5], desc[6]); }
        if desc[1] == 5 && cur.2 == 0x0E && cur.3 == 2 && desc[2] & 0x80 != 0 && matches!(desc[3] & 3, 1 | 2) {
            vs_if = cur.0; alt = cur.1; ep = desc[2] & 0x0F; mps = (u16::from_le_bytes([desc[4], desc[5]]) & 0x7FF) as usize;
            bulk = desc[3] & 3 == 2;
        }
    }
    println!("VideoStreaming interface {vs_if} alt {alt}: {} IN ep{ep} max packet {mps}", if bulk { "bulk" } else { "iso" });
    h.ctrl_out([0, 9, 1, 0, 0, 0, 0, 0], vec![]);
    h.ctrl_out([0x01, 0x0B, 0, 0, vs_if, 0, 0, 0], vec![]); // SET_INTERFACE alt 0, as uvcvideo does
    let mut probe = h.ctrl_in([0xA1, 0x81, 0, 1, vs_if, 0, 48, 0]); // GET_CUR probe
    println!("GET_CUR probe returned {} bytes: {:02x?}", probe.len(), &probe[..probe.len().min(26)]);
    probe.resize(48, 0);
    probe[2] = 1; probe[3] = 1; // format 1, frame 1
    probe[4..8].copy_from_slice(&1_000_000u32.to_le_bytes()); // 10 fps
    h.ctrl_out([0x21, 0x01, 0, 1, vs_if, 0, 48, 0], probe.clone());
    let probe = h.ctrl_in([0xA1, 0x81, 0, 1, vs_if, 0, 48, 0]);
    let max_frame = u32::from_le_bytes([probe[18], probe[19], probe[20], probe[21]]);
    let interval = u32::from_le_bytes([probe[4], probe[5], probe[6], probe[7]]);
    println!("probe: format {} frame {} interval {} ({} fps) max frame size {}", probe[2], probe[3], interval, 10_000_000 / interval.max(1), max_frame);
    h.ctrl_out([0x21, 0x01, 0, 2, vs_if, 0, 48, 0], probe.clone()); // COMMIT
    let max_payload = u32::from_le_bytes([probe[22], probe[23], probe[24], probe[25]]) as usize;
    println!("max payload transfer {max_payload}");
    if alt != 0 { h.ctrl_out([0x01, 0x0B, alt, 0, vs_if, 0, 0, 0], vec![]); } // SET_INTERFACE
    let t0 = h.m.time_us();
    let (mut frames, mut cur_frame, mut fid) = (Vec::<Vec<u8>>::new(), Vec::new(), None);
    while frames.len() < want_frames {
        let pkts: Vec<Vec<u8>> = if bulk {
            let c = h.xfer(Submit { seqnum: 0, devid: 0, dir_in: true, ep, flags: 0, length: max_payload.max(mps), start_frame: 0, interval: 0, setup: [0; 8], out_data: vec![], iso: vec![] });
            vec![c.data]
        } else {
            let iso: Vec<IsoDesc> = (0..8).map(|i| IsoDesc { offset: (i * mps) as u32, length: mps as u32, ..Default::default() }).collect();
            let c = h.xfer(Submit { seqnum: 0, devid: 0, dir_in: true, ep, flags: 0, length: 8 * mps, start_frame: 0, interval: 1, setup: [0; 8], out_data: vec![], iso });
            let mut off = 0;
            c.iso.iter().map(|d| { let p = c.data[off..off + d.actual_length as usize].to_vec(); off += d.actual_length as usize; p }).collect()
        };
        for pkt in &pkts {
            if pkt.len() < 2 { continue; }
            let (hl, bfh) = (pkt[0] as usize, pkt[1]);
            if fid.is_some_and(|f| f != bfh & 1) && !cur_frame.is_empty() { frames.push(std::mem::take(&mut cur_frame)); }
            fid = Some(bfh & 1);
            cur_frame.extend_from_slice(&pkt[hl.min(pkt.len())..]);
            if bfh & 2 != 0 { frames.push(std::mem::take(&mut cur_frame)); }
        }
        assert!(h.m.time_us() - t0 < 120_000_000, "no frames");
    }
    let dt = (h.m.time_us() - t0) as f64 / 1e6;
    for (i, f) in frames.iter().enumerate() {
        println!("frame {i}: {} bytes", f.len());
        std::fs::write(out_dir.join(format!("frame{i}.yuy2")), f).unwrap();
    }
    println!("{} frames in {:.2} emulated s; {} bytes moved", frames.len(), dt, h.eng.stats.bytes_in);
}
