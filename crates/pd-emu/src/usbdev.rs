//! Turns host URBs into packet-level transactions on the emulated RP2350 USB
//! controller (the same SETUP / IN / OUT tokens a real host controller would
//! put on the wire), and tracks what the firmware exposes.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use rp2350_usb::Controller;
use rp2350_usb::SetupPacket;
use rp2350_usb::endpoint::{InResponse, OutResponse};

use crate::usbip::{
    Completion, ECONNRESET, ENODEV, EPIPE, ETIMEDOUT, IsoDesc, Submit, URB_ZERO_PACKET,
};

/// Endpoint transfer type (bmAttributes & 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpType {
    Control,
    Iso,
    Bulk,
    Interrupt,
}

#[derive(Debug, Clone, Copy)]
pub struct EpInfo {
    pub kind: EpType,
    pub max_packet: usize,
    /// bInterval: for full-speed interrupt endpoints, the polling period in
    /// frames (ms). A real host never polls faster than this.
    pub interval: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceInfo {
    pub number: u8,
    pub alt: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub name: String,
}

/// Parsed descriptors of the device currently on the bus.
#[derive(Debug, Clone, Default)]
pub struct DeviceDescriptors {
    pub device: Vec<u8>,
    pub config: Vec<u8>,
    pub manufacturer: String,
    pub product: String,
    pub serial: String,
}

impl DeviceDescriptors {
    #[must_use]
    pub fn vid(&self) -> u16 {
        le16(&self.device, 8)
    }
    #[must_use]
    pub fn pid(&self) -> u16 {
        le16(&self.device, 10)
    }
    #[must_use]
    pub fn bcd_device(&self) -> u16 {
        le16(&self.device, 12)
    }
    #[must_use]
    pub fn max_packet0(&self) -> usize {
        self.device.get(7).copied().unwrap_or(64).max(8) as usize
    }

    /// Interfaces (alternate setting 0 only) in config order.
    #[must_use]
    pub fn interfaces(&self) -> Vec<InterfaceInfo> {
        let mut out = Vec::new();
        for d in descriptors(&self.config) {
            if d.len() >= 9 && d[1] == 4 && d[3] == 0 {
                out.push(InterfaceInfo {
                    number: d[2],
                    alt: d[3],
                    class: d[5],
                    subclass: d[6],
                    protocol: d[7],
                    name: String::new(),
                });
            }
        }
        out
    }

    /// Endpoints of every interface / alt setting.
    #[must_use]
    pub fn endpoints(&self) -> HashMap<u8, EpInfo> {
        let mut map = HashMap::new();
        for d in descriptors(&self.config) {
            if d.len() >= 7 && d[1] == 5 {
                let kind = match d[3] & 3 {
                    0 => EpType::Control,
                    1 => EpType::Iso,
                    2 => EpType::Bulk,
                    _ => EpType::Interrupt,
                };
                let mps = (le16(d, 4) & 0x7FF) as usize;
                let e = map.entry(d[2]).or_insert(EpInfo { kind, max_packet: mps, interval: d[6] });
                e.interval = e.interval.max(d[6]);
                // Alternate settings of the same endpoint (UVC) can grow it.
                e.max_packet = e.max_packet.max(mps);
                e.kind = kind;
            }
        }
        map
    }
}

fn le16(b: &[u8], i: usize) -> u16 {
    if b.len() >= i + 2 {
        u16::from_le_bytes([b[i], b[i + 1]])
    } else {
        0
    }
}

/// Split a configuration blob into individual descriptors.
#[must_use]
pub fn descriptors(blob: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 <= blob.len() {
        let len = blob[i] as usize;
        if len < 2 || i + len > blob.len() {
            break;
        }
        out.push(&blob[i..i + len]);
        i += len;
    }
    out
}

/// Human-readable USB class name.
#[must_use]
pub fn class_name(class: u8, subclass: u8, protocol: u8) -> &'static str {
    match (class, subclass, protocol) {
        (0x01, 0x01, _) => "Audio control",
        (0x01, 0x03, _) => "MIDI",
        (0x01, _, _) => "Audio",
        (0x02, _, _) => "Serial (CDC)",
        (0x03, 1, 1) => "Keyboard",
        (0x03, 1, 2) => "Mouse",
        (0x03, _, _) => "HID",
        (0x08, _, _) => "Mass storage",
        (0x0A, _, _) => "Serial data",
        (0x0B, _, _) => "Smart card",
        (0x0E, 1, _) => "Camera control",
        (0x0E, 2, _) => "Camera stream",
        (0x0E, _, _) => "Video",
        (0xE0, _, _) => "Wireless",
        (0xEF, _, _) => "Misc",
        (0xFE, _, _) => "DFU / app",
        (0xFF, _, _) => "Vendor",
        _ => "Other",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Setup,
    DataIn,
    DataOut,
    StatusIn,
    StatusOut,
    Transfer,
}

#[derive(Debug)]
struct Pending {
    urb: Submit,
    stage: Stage,
    data: Vec<u8>,
    sent: usize,
    zlp_sent: bool,
    iso_index: usize,
    iso_data: Vec<u8>,
    last_frame: Option<u16>,
    started: Instant,
    /// Internal request (descriptor probe) rather than a host URB.
    internal: bool,
}

/// Statistics shown in the UI.
#[derive(Debug, Clone, Copy, Default)]
pub struct UsbStats {
    pub urbs: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub stalls: u64,
}

/// The device-side URB engine.
pub struct UsbEngine {
    pending: VecDeque<Pending>,
    eps: HashMap<u8, EpInfo>,
    maxp0: usize,
    frame: u16,
    pub stats: UsbStats,
    /// Packets from the last control IN/OUT that were observed, for diagnostics.
    pub last_error: Option<String>,
    /// Completed internal (probe) transfers: seqnum -> result.
    internal_done: HashMap<u32, Completion>,
    next_internal: u32,
    /// Configuration descriptor captured from host GET_DESCRIPTOR(CONFIG).
    pub captured_config: Option<Vec<u8>>,
    /// Frame of the last transaction on each interrupt endpoint.
    last_poll: HashMap<u8, u16>,
}

/// A control transfer that the host is waiting on is abandoned after this
/// long without progress; the host will have timed out by then anyway.
const CONTROL_TIMEOUT: Duration = Duration::from_secs(8);

impl Default for UsbEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl UsbEngine {
    #[must_use]
    pub fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            eps: HashMap::new(),
            maxp0: 64,
            frame: 0,
            stats: UsbStats::default(),
            last_error: None,
            internal_done: HashMap::new(),
            next_internal: 0x8000_0000,
            captured_config: None,
            last_poll: HashMap::new(),
        }
    }

    pub fn set_descriptors(&mut self, d: &DeviceDescriptors) {
        self.maxp0 = d.max_packet0();
        self.eps = d.endpoints();
    }

    #[must_use]
    pub fn frame(&self) -> u16 {
        self.frame
    }

    /// Drop every queued URB (device unplugged / reset). Returns the seqnums
    /// of host URBs that were dropped.
    pub fn clear(&mut self) -> Vec<u32> {
        let dropped = self
            .pending
            .drain(..)
            .filter(|p| !p.internal)
            .map(|p| p.urb.seqnum)
            .collect();
        self.internal_done.clear();
        dropped
    }

    #[must_use]
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn submit(&mut self, urb: Submit) {
        self.push(urb, false);
    }

    fn push(&mut self, urb: Submit, internal: bool) {
        let stage = if urb.ep == 0 { Stage::Setup } else { Stage::Transfer };
        self.pending.push_back(Pending {
            urb,
            stage,
            data: Vec::new(),
            sent: 0,
            zlp_sent: false,
            iso_index: 0,
            iso_data: Vec::new(),
            last_frame: None,
            started: Instant::now(),
            internal,
        });
    }

    /// Queue an internal control-IN request (used to read descriptors before
    /// the device is exported). Returns a ticket for [`Self::take_internal`].
    pub fn internal_control_in(&mut self, setup: [u8; 8]) -> u32 {
        self.next_internal = self.next_internal.wrapping_add(1) | 0x8000_0000;
        let ticket = self.next_internal;
        let length = u16::from_le_bytes([setup[6], setup[7]]) as usize;
        self.push(
            Submit {
                seqnum: ticket,
                devid: 0,
                dir_in: true,
                ep: 0,
                flags: 0,
                length,
                start_frame: 0,
                interval: 0,
                setup,
                out_data: Vec::new(),
                iso: Vec::new(),
            },
            true,
        );
        ticket
    }

    pub fn take_internal(&mut self, ticket: u32) -> Option<Completion> {
        self.internal_done.remove(&ticket)
    }

    /// Remove a URB the host gave up on. Returns `true` if it was still queued.
    pub fn unlink(&mut self, seqnum: u32) -> bool {
        if let Some(i) = self
            .pending
            .iter()
            .position(|p| !p.internal && p.urb.seqnum == seqnum)
        {
            self.pending.remove(i);
            true
        } else {
            false
        }
    }

    /// Advance the frame counter (called once per emulated millisecond).
    pub fn start_of_frame(&mut self, ctrl: &Controller) {
        self.frame = (self.frame + 1) & 0x7FF;
        ctrl.host_sof(self.frame);
    }

    /// Give every endpoint's oldest URB a chance to move. Returns completed
    /// host URBs. `progress` is set when any packet moved.
    pub fn service(&mut self, ctrl: &Controller, progress: &mut bool) -> Vec<Completion> {
        let mut done = Vec::new();
        let mut busy: Vec<(u8, bool)> = Vec::new();
        let mut i = 0;
        while i < self.pending.len() {
            let key = {
                let p = &self.pending[i];
                if p.urb.ep == 0 { (0, false) } else { (p.urb.ep, p.urb.dir_in) }
            };
            if busy.contains(&key) {
                i += 1;
                continue;
            }
            busy.push(key);
            let mut p = self.pending.remove(i).expect("index in range");
            let result = if p.urb.ep == 0 {
                self.step_control(ctrl, &mut p, progress)
            } else {
                self.step_transfer(ctrl, &mut p, progress)
            };
            match result {
                Some(c) => {
                    self.stats.urbs += 1;
                    if c.status == EPIPE {
                        self.stats.stalls += 1;
                    }
                    if p.internal {
                        self.internal_done.insert(c.seqnum, c);
                    } else {
                        done.push(c);
                    }
                    // `i` now points at the next element.
                }
                None => {
                    self.pending.insert(i, p);
                    i += 1;
                }
            }
        }
        done
    }

    fn complete(p: &Pending, status: i32) -> Completion {
        if status != 0 && std::env::var_os("PD_USB_TRACE").is_some() {
            eprintln!(
                "[usb] ep{} {} failed with {status} in stage {:?} (setup {:02x?}, {} bytes so far)",
                p.urb.ep, if p.urb.dir_in { "IN" } else { "OUT" }, p.stage, p.urb.setup,
                if p.urb.dir_in { p.data.len() } else { p.sent }
            );
        }
        Completion {
            seqnum: p.urb.seqnum,
            status,
            data: if p.urb.dir_in { p.data.clone() } else { Vec::new() },
            out_actual: if p.urb.dir_in { 0 } else { p.sent },
            dir_in: p.urb.dir_in,
            start_frame: p.urb.start_frame,
            iso: Vec::new(),
            error_count: 0,
        }
    }

    fn step_control(
        &mut self,
        ctrl: &Controller,
        p: &mut Pending,
        progress: &mut bool,
    ) -> Option<Completion> {
        let setup = SetupPacket::from_bytes(&p.urb.setup);
        let wlen = setup.w_length as usize;
        let data_in = setup.bm_request_type & 0x80 != 0;
        if p.started.elapsed() > CONTROL_TIMEOUT {
            self.last_error = Some(format!(
                "control request {:02x} {:02x} timed out in {:?}",
                setup.bm_request_type, setup.b_request, p.stage
            ));
            return Some(Self::complete(p, ETIMEDOUT));
        }
        loop {
            match p.stage {
                Stage::Setup => {
                    // A hub-style port reset sent by some USB/IP clients.
                    if setup.bm_request_type == 0x23 && setup.b_request == 3 && setup.w_value == 4
                    {
                        ctrl.host_bus_reset();
                        *progress = true;
                        return Some(Self::complete(p, 0));
                    }
                    if !ctrl.host_setup(&setup) {
                        return Some(Self::complete(p, ENODEV));
                    }
                    *progress = true;
                    p.stage = if wlen == 0 {
                        Stage::StatusIn
                    } else if data_in {
                        Stage::DataIn
                    } else {
                        Stage::DataOut
                    };
                }
                Stage::DataIn => match ctrl.host_in(0) {
                    InResponse::Data(pkt) => {
                        *progress = true;
                        let room = wlen.saturating_sub(p.data.len());
                        let bytes = pkt.bytes();
                        p.data.extend_from_slice(&bytes[..bytes.len().min(room)]);
                        self.stats.bytes_in += bytes.len() as u64;
                        if bytes.len() < self.maxp0 || p.data.len() >= wlen {
                            p.stage = Stage::StatusOut;
                        }
                    }
                    InResponse::Nak => return None,
                    InResponse::Stall => return Some(Self::complete(p, EPIPE)),
                    InResponse::NoDevice => return Some(Self::complete(p, ENODEV)),
                },
                Stage::DataOut => {
                    let end = (p.sent + self.maxp0).min(p.urb.out_data.len().min(wlen));
                    match ctrl.host_out(0, &p.urb.out_data[p.sent..end]) {
                        OutResponse::Ack { .. } => {
                            *progress = true;
                            self.stats.bytes_out += (end - p.sent) as u64;
                            p.sent = end;
                            if p.sent >= wlen.min(p.urb.out_data.len()) {
                                p.stage = Stage::StatusIn;
                            }
                        }
                        OutResponse::Nak => return None,
                        OutResponse::Stall => return Some(Self::complete(p, EPIPE)),
                        OutResponse::NoDevice => return Some(Self::complete(p, ENODEV)),
                    }
                }
                Stage::StatusIn => match ctrl.host_in(0) {
                    InResponse::Data(_) => {
                        *progress = true;
                        self.after_control_ok(&setup, p);
                        return Some(Self::complete(p, 0));
                    }
                    InResponse::Nak => return None,
                    InResponse::Stall => return Some(Self::complete(p, EPIPE)),
                    InResponse::NoDevice => return Some(Self::complete(p, ENODEV)),
                },
                Stage::StatusOut => match ctrl.host_out(0, &[]) {
                    OutResponse::Ack { .. } => {
                        *progress = true;
                        self.after_control_ok(&setup, p);
                        return Some(Self::complete(p, 0));
                    }
                    OutResponse::Nak => return None,
                    OutResponse::Stall => return Some(Self::complete(p, EPIPE)),
                    OutResponse::NoDevice => return Some(Self::complete(p, ENODEV)),
                },
                Stage::Transfer => unreachable!("control URBs never use Transfer"),
            }
        }
    }

    fn after_control_ok(&mut self, setup: &SetupPacket, p: &Pending) {
        // GET_DESCRIPTOR(CONFIGURATION) with the full length: learn endpoints.
        if setup.bm_request_type == 0x80
            && setup.b_request == 6
            && setup.w_value >> 8 == 2
            && p.data.len() > 9
            && p.data.len() >= le16(&p.data, 2) as usize
        {
            let cfg = p.data.clone();
            let d = DeviceDescriptors {
                config: cfg.clone(),
                ..Default::default()
            };
            for (k, v) in d.endpoints() {
                self.eps.insert(k, v);
            }
            self.captured_config = Some(cfg);
        }
        // GET_DESCRIPTOR(DEVICE): learn EP0 max packet size.
        if setup.bm_request_type == 0x80 && setup.b_request == 6 && setup.w_value >> 8 == 1
            && p.data.len() >= 8
        {
            self.maxp0 = (p.data[7] as usize).max(8);
        }
    }

    fn ep_info(&self, ep: u8, dir_in: bool) -> EpInfo {
        let addr = ep | if dir_in { 0x80 } else { 0 };
        self.eps.get(&addr).copied().unwrap_or(EpInfo {
            kind: EpType::Bulk,
            max_packet: 64,
            interval: 0,
        })
    }

    fn step_transfer(
        &mut self,
        ctrl: &Controller,
        p: &mut Pending,
        progress: &mut bool,
    ) -> Option<Completion> {
        let info = self.ep_info(p.urb.ep, p.urb.dir_in);
        let ep = p.urb.ep as usize;
        if !p.urb.iso.is_empty() || info.kind == EpType::Iso {
            return self.step_iso(ctrl, p, progress, info);
        }
        let mps = info.max_packet.max(1);
        // Interrupt endpoints are polled once per bInterval frames, like a real
        // host controller does. Answering faster floods the host with reports
        // back to back, which e.g. Windows' HID stack can process out of order.
        let addr = p.urb.ep | if p.urb.dir_in { 0x80 } else { 0 };
        if info.kind == EpType::Interrupt {
            let interval = u16::from(info.interval.max(1));
            if let Some(&last) = self.last_poll.get(&addr) {
                if self.frame.wrapping_sub(last) & 0x7FF < interval {
                    return None;
                }
            }
        }
        if p.urb.dir_in {
            if info.kind == EpType::Interrupt {
                // One transaction per poll; record it whether or not data came.
                return match ctrl.host_in(ep) {
                    InResponse::Data(pkt) => {
                        *progress = true;
                        self.last_poll.insert(addr, self.frame);
                        let bytes = pkt.bytes();
                        let room = p.urb.length.saturating_sub(p.data.len());
                        p.data.extend_from_slice(&bytes[..bytes.len().min(room)]);
                        self.stats.bytes_in += bytes.len() as u64;
                        if bytes.len() < mps || p.data.len() >= p.urb.length {
                            Some(Self::complete(p, 0))
                        } else {
                            None
                        }
                    }
                    InResponse::Nak => None,
                    InResponse::Stall => Some(Self::complete(p, EPIPE)),
                    InResponse::NoDevice => Some(Self::complete(p, ENODEV)),
                };
            }
            loop {
                match ctrl.host_in(ep) {
                    InResponse::Data(pkt) => {
                        *progress = true;
                        let bytes = pkt.bytes();
                        let room = p.urb.length.saturating_sub(p.data.len());
                        p.data.extend_from_slice(&bytes[..bytes.len().min(room)]);
                        self.stats.bytes_in += bytes.len() as u64;
                        if bytes.len() < mps || p.data.len() >= p.urb.length {
                            return Some(Self::complete(p, 0));
                        }
                    }
                    InResponse::Nak => return None,
                    InResponse::Stall => return Some(Self::complete(p, EPIPE)),
                    InResponse::NoDevice => return Some(Self::complete(p, ENODEV)),
                }
            }
        } else {
            let total = p.urb.out_data.len();
            loop {
                let need_zlp = total == 0
                    || (p.sent == total
                        && total % mps == 0
                        && p.urb.flags & URB_ZERO_PACKET != 0
                        && !p.zlp_sent);
                if p.sent >= total && !need_zlp {
                    return Some(Self::complete(p, 0));
                }
                let end = (p.sent + mps).min(total);
                match ctrl.host_out(ep, &p.urb.out_data[p.sent..end]) {
                    OutResponse::Ack { .. } => {
                        *progress = true;
                        self.stats.bytes_out += (end - p.sent) as u64;
                        if end == p.sent {
                            p.zlp_sent = true;
                            if total == 0 {
                                return Some(Self::complete(p, 0));
                            }
                        }
                        p.sent = end;
                    }
                    OutResponse::Nak => return None,
                    OutResponse::Stall => return Some(Self::complete(p, EPIPE)),
                    OutResponse::NoDevice => return Some(Self::complete(p, ENODEV)),
                }
            }
        }
    }

    /// Isochronous: one packet per (emulated) frame, no retries, no handshake.
    fn step_iso(
        &mut self,
        ctrl: &Controller,
        p: &mut Pending,
        progress: &mut bool,
        _info: EpInfo,
    ) -> Option<Completion> {
        let ep = p.urb.ep as usize;
        if p.urb.iso.is_empty() {
            // An iso URB without packets: complete it empty.
            return Some(Self::complete(p, 0));
        }
        if p.last_frame == Some(self.frame) {
            return None;
        }
        p.last_frame = Some(self.frame);
        let idx = p.iso_index;
        let desc_len = p.urb.iso[idx].length as usize;
        if p.urb.dir_in {
            let mut actual = 0;
            if let InResponse::Data(pkt) = ctrl.host_in(ep) {
                *progress = true;
                let bytes = pkt.bytes();
                let n = bytes.len().min(desc_len);
                p.iso_data.extend_from_slice(&bytes[..n]);
                self.stats.bytes_in += n as u64;
                actual = n;
            }
            p.urb.iso[idx].actual_length = actual as u32;
            p.urb.iso[idx].status = 0;
        } else {
            let off = p.urb.iso[idx].offset as usize;
            let end = (off + desc_len).min(p.urb.out_data.len());
            let chunk = &p.urb.out_data[off.min(end)..end];
            if let OutResponse::Ack { .. } = ctrl.host_out(ep, chunk) {
                *progress = true;
                self.stats.bytes_out += chunk.len() as u64;
                p.urb.iso[idx].actual_length = chunk.len() as u32;
            }
            p.sent += chunk.len();
        }
        p.iso_index += 1;
        if p.iso_index < p.urb.iso.len() {
            return None;
        }
        let mut c = Self::complete(p, 0);
        c.data = std::mem::take(&mut p.iso_data);
        c.iso = p.urb.iso.iter().map(|d| IsoDesc { ..*d }).collect();
        c.start_frame = i32::from(self.frame) - c.iso.len() as i32 + 1;
        Some(c)
    }
}

/// Seqnums of URBs dropped because the device went away, completed with
/// `-ECONNRESET` so the host does not wait forever.
#[must_use]
pub fn dropped_completions(seqnums: &[u32]) -> Vec<Completion> {
    seqnums
        .iter()
        .map(|&s| Completion {
            seqnum: s,
            status: ECONNRESET,
            ..Default::default()
        })
        .collect()
}
