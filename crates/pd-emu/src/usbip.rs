//! USB/IP wire protocol (server / "stub" side).
//!
//! The emulated board is exported exactly like `usbipd` exports a physical USB
//! device: the operating system's USB/IP client (Linux `vhci_hcd`, or
//! usbip-win2 on Windows) imports it and from then on every USB request the OS
//! makes is forwarded here as a URB. Nothing on the PC side is simulated.
//!
//! All integers on the wire are big-endian. Reference:
//! <https://docs.kernel.org/usb/usbip_protocol.html>

use std::io::{self, Read, Write};

pub const USBIP_VERSION: u16 = 0x0111;
pub const OP_REQ_DEVLIST: u16 = 0x8005;
pub const OP_REP_DEVLIST: u16 = 0x0005;
pub const OP_REQ_IMPORT: u16 = 0x8003;
pub const OP_REP_IMPORT: u16 = 0x0003;

pub const CMD_SUBMIT: u32 = 1;
pub const CMD_UNLINK: u32 = 2;
pub const RET_SUBMIT: u32 = 3;
pub const RET_UNLINK: u32 = 4;

pub const DIR_OUT: u32 = 0;
pub const DIR_IN: u32 = 1;

/// `USB_SPEED_FULL` from the kernel's `enum usb_device_speed`.
pub const SPEED_FULL: u32 = 2;

/// Linux URB transfer flag: send a zero-length packet after a full last packet.
pub const URB_ZERO_PACKET: u32 = 0x0040;

pub const EPIPE: i32 = -32;
pub const ENODEV: i32 = -19;
pub const ECONNRESET: i32 = -104;
pub const ETIMEDOUT: i32 = -110;
pub const EOVERFLOW: i32 = -75;

/// Bus id the board is exported under (`usbip attach -b 1-1`).
pub const BUSID: &str = "1-1";
pub const BUSNUM: u32 = 1;
pub const DEVNUM: u32 = 2;

/// Summary of the device the way `OP_REP_DEVLIST` / `OP_REP_IMPORT` describe it.
#[derive(Debug, Clone, Default)]
pub struct ExportedDevice {
    pub id_vendor: u16,
    pub id_product: u16,
    pub bcd_device: u16,
    pub device_class: u8,
    pub device_subclass: u8,
    pub device_protocol: u8,
    pub configuration_value: u8,
    pub num_configurations: u8,
    /// (class, subclass, protocol) per interface
    pub interfaces: Vec<(u8, u8, u8)>,
}

impl ExportedDevice {
    fn write_common(&self, out: &mut Vec<u8>) {
        let mut path = [0u8; 256];
        let p = b"/sys/devices/picoducky/usb1/1-1";
        path[..p.len()].copy_from_slice(p);
        out.extend_from_slice(&path);
        let mut busid = [0u8; 32];
        busid[..BUSID.len()].copy_from_slice(BUSID.as_bytes());
        out.extend_from_slice(&busid);
        out.extend_from_slice(&BUSNUM.to_be_bytes());
        out.extend_from_slice(&DEVNUM.to_be_bytes());
        out.extend_from_slice(&SPEED_FULL.to_be_bytes());
        out.extend_from_slice(&self.id_vendor.to_be_bytes());
        out.extend_from_slice(&self.id_product.to_be_bytes());
        out.extend_from_slice(&self.bcd_device.to_be_bytes());
        out.push(self.device_class);
        out.push(self.device_subclass);
        out.push(self.device_protocol);
        out.push(self.configuration_value);
        out.push(self.num_configurations);
        out.push(self.interfaces.len() as u8);
    }

    #[must_use]
    pub fn devlist_reply(this: Option<&Self>) -> Vec<u8> {
        let mut out = op_header(OP_REP_DEVLIST, 0);
        match this {
            None => out.extend_from_slice(&0u32.to_be_bytes()),
            Some(dev) => {
                out.extend_from_slice(&1u32.to_be_bytes());
                dev.write_common(&mut out);
                for &(c, s, p) in &dev.interfaces {
                    out.extend_from_slice(&[c, s, p, 0]);
                }
            }
        }
        out
    }

    #[must_use]
    pub fn import_reply(this: Option<&Self>) -> Vec<u8> {
        match this {
            None => op_header(OP_REP_IMPORT, 1),
            Some(dev) => {
                let mut out = op_header(OP_REP_IMPORT, 0);
                dev.write_common(&mut out);
                out
            }
        }
    }
}

#[must_use]
pub fn op_header(code: u16, status: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(320);
    out.extend_from_slice(&USBIP_VERSION.to_be_bytes());
    out.extend_from_slice(&code.to_be_bytes());
    out.extend_from_slice(&status.to_be_bytes());
    out
}

/// One isochronous packet descriptor.
#[derive(Debug, Clone, Copy, Default)]
pub struct IsoDesc {
    pub offset: u32,
    pub length: u32,
    pub actual_length: u32,
    pub status: i32,
}

/// A decoded `USBIP_CMD_SUBMIT`.
#[derive(Debug, Clone)]
pub struct Submit {
    pub seqnum: u32,
    pub devid: u32,
    pub dir_in: bool,
    pub ep: u8,
    pub flags: u32,
    pub length: usize,
    pub start_frame: i32,
    pub interval: i32,
    pub setup: [u8; 8],
    pub out_data: Vec<u8>,
    pub iso: Vec<IsoDesc>,
}

/// A command received from the importing host after `OP_REQ_IMPORT`.
#[derive(Debug, Clone)]
pub enum Command {
    Submit(Submit),
    Unlink { seqnum: u32, devid: u32, victim: u32 },
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// Read one URB command. Returns `Ok(None)` on a clean EOF.
pub fn read_command(stream: &mut impl Read) -> io::Result<Option<Command>> {
    let mut hdr = [0u8; 48];
    match stream.read_exact(&mut hdr) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let command = be32(&hdr[0..]);
    let seqnum = be32(&hdr[4..]);
    let devid = be32(&hdr[8..]);
    let direction = be32(&hdr[12..]);
    let ep = be32(&hdr[16..]) as u8;
    match command {
        CMD_SUBMIT => {
            let flags = be32(&hdr[20..]);
            let length = be32(&hdr[24..]) as i32;
            let start_frame = be32(&hdr[28..]) as i32;
            let npackets = be32(&hdr[32..]) as i32;
            let interval = be32(&hdr[36..]) as i32;
            let mut setup = [0u8; 8];
            setup.copy_from_slice(&hdr[40..48]);
            let length = length.max(0) as usize;
            let dir_in = direction == DIR_IN;
            let mut out_data = Vec::new();
            if !dir_in && length > 0 {
                out_data = vec![0u8; length];
                stream.read_exact(&mut out_data)?;
            }
            let mut iso = Vec::new();
            if npackets > 0 {
                let mut raw = vec![0u8; npackets as usize * 16];
                stream.read_exact(&mut raw)?;
                for c in raw.chunks_exact(16) {
                    iso.push(IsoDesc {
                        offset: be32(&c[0..]),
                        length: be32(&c[4..]),
                        actual_length: 0,
                        status: 0,
                    });
                }
            }
            Ok(Some(Command::Submit(Submit {
                seqnum,
                devid,
                dir_in,
                ep,
                flags,
                length,
                start_frame,
                interval,
                setup,
                out_data,
                iso,
            })))
        }
        CMD_UNLINK => Ok(Some(Command::Unlink {
            seqnum,
            devid,
            victim: be32(&hdr[20..]),
        })),
        other => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unknown USB/IP command {other:#x}"),
        )),
    }
}

/// Completed URB, ready to be sent back as `USBIP_RET_SUBMIT`.
#[derive(Debug, Clone, Default)]
pub struct Completion {
    pub seqnum: u32,
    pub status: i32,
    /// IN data. For isochronous transfers this is already packed (each
    /// packet's `actual_length` bytes back to back), as the protocol requires.
    pub data: Vec<u8>,
    /// For OUT transfers: how many bytes were accepted.
    pub out_actual: usize,
    pub dir_in: bool,
    pub start_frame: i32,
    pub iso: Vec<IsoDesc>,
    pub error_count: i32,
}

#[must_use]
pub fn encode_ret_submit(c: &Completion) -> Vec<u8> {
    let mut out = Vec::with_capacity(48 + c.data.len() + c.iso.len() * 16);
    out.extend_from_slice(&RET_SUBMIT.to_be_bytes());
    out.extend_from_slice(&c.seqnum.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); // devid
    out.extend_from_slice(&0u32.to_be_bytes()); // direction
    out.extend_from_slice(&0u32.to_be_bytes()); // ep
    out.extend_from_slice(&c.status.to_be_bytes());
    let actual = if c.iso.is_empty() {
        if c.dir_in { c.data.len() } else { c.out_actual }
    } else {
        c.iso.iter().map(|d| d.actual_length as usize).sum()
    };
    out.extend_from_slice(&(actual as i32).to_be_bytes());
    out.extend_from_slice(&c.start_frame.to_be_bytes());
    let np: i32 = if c.iso.is_empty() { 0 } else { c.iso.len() as i32 };
    out.extend_from_slice(&np.to_be_bytes());
    out.extend_from_slice(&c.error_count.to_be_bytes());
    out.extend_from_slice(&[0u8; 8]);
    if c.dir_in {
        out.extend_from_slice(&c.data);
    }
    for d in &c.iso {
        out.extend_from_slice(&d.offset.to_be_bytes());
        out.extend_from_slice(&d.length.to_be_bytes());
        out.extend_from_slice(&d.actual_length.to_be_bytes());
        out.extend_from_slice(&d.status.to_be_bytes());
    }
    out
}

#[must_use]
pub fn encode_ret_unlink(seqnum: u32, status: i32) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    out.extend_from_slice(&RET_UNLINK.to_be_bytes());
    out.extend_from_slice(&seqnum.to_be_bytes());
    out.extend_from_slice(&[0u8; 12]);
    out.extend_from_slice(&status.to_be_bytes());
    out.extend_from_slice(&[0u8; 24]);
    out
}

/// Read the 8-byte operation header that starts every connection.
pub fn read_op_header(stream: &mut impl Read) -> io::Result<(u16, u16, u32)> {
    let mut h = [0u8; 8];
    stream.read_exact(&mut h)?;
    Ok((
        u16::from_be_bytes([h[0], h[1]]),
        u16::from_be_bytes([h[2], h[3]]),
        be32(&h[4..]),
    ))
}

/// Client side of `OP_REQ_IMPORT` (used by the Linux attach helper).
pub fn client_import(stream: &mut (impl Read + Write), busid: &str) -> io::Result<u32> {
    let mut req = op_header(OP_REQ_IMPORT, 0);
    let mut b = [0u8; 32];
    b[..busid.len()].copy_from_slice(busid.as_bytes());
    req.extend_from_slice(&b);
    stream.write_all(&req)?;
    let (_ver, code, status) = read_op_header(stream)?;
    if code != OP_REP_IMPORT || status != 0 {
        return Err(io::Error::other(format!(
            "import refused (code {code:#x}, status {status})"
        )));
    }
    let mut dev = [0u8; 312];
    stream.read_exact(&mut dev)?;
    let busnum = be32(&dev[288..]);
    let devnum = be32(&dev[292..]);
    let speed = be32(&dev[296..]);
    let _ = speed;
    Ok((busnum << 16) | devnum)
}
