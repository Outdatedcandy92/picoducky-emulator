//! XIP_QMI peripheral stub / XIP_QMI 外设桩
//!
//! The QMI register block is plain storage. Flash timing and command formats
//! are not interpreted: writes are accepted and read back so the boot flash
//! routines can program `M0`/`M1` and observe the values they wrote.
//! QMI 寄存器块为普通存储。不解释 Flash 时序与命令格式：写入被接受并可回读，
//! 使启动阶段的 Flash 例程能够配置 `M0`/`M1` 并观察自己写入的值。

use std::collections::VecDeque;

use rp2350_core::mmio::{MmioDevice, MmioWindow, RegisterFile};

use super::map;

/// XIP_QMI register block / XIP_QMI 寄存器块
#[derive(Debug)]
pub struct XipQmi {
    regs: RegisterFile,
    /// PicoDucky patch: direct-mode SPI transaction state (see `spi_byte`).
    cmd: Vec<u8>,
    rx: VecDeque<u32>,
}

const DIRECT_CSR: u32 = 0x00;
const DIRECT_TX: u32 = 0x04;
const DIRECT_RX: u32 = 0x08;
const CSR_ASSERT_CS0N: u32 = 1 << 2;
const CSR_TXEMPTY: u32 = 1 << 11;
const CSR_RXEMPTY: u32 = 1 << 16;
const CSR_RXFULL: u32 = 1 << 17;
const CSR_STATUS_MASK: u32 = 0x001F_0FC2; // BUSY, TX/RX levels, FULL/EMPTY flags
const TX_NOPUSH: u32 = 1 << 20;
const TX_DWIDTH: u32 = 1 << 18;
/// Emulated flash part: Winbond W25Q128JV, 16 MiB (matches the XIP window).
const JEDEC_ID: [u8; 3] = [0xEF, 0x40, 0x18];

impl XipQmi {
    /// Response byte clocked out while the host shifts in `byte`.
    fn spi_byte(&mut self, byte: u8) -> u8 {
        let index = self.cmd.len();
        self.cmd.push(byte);
        if index == 0 {
            return 0xFF;
        }
        match self.cmd[0] {
            0x9F => JEDEC_ID.get(index - 1).copied().unwrap_or(0xFF), // read JEDEC ID
            0x05 => 0x00,                                             // status 1: not busy
            0x35 => 0x02,                                             // status 2: QE set
            0x15 => 0x60,                                             // status 3
            0x4B if index >= 5 => [0x50, 0x44, 0x55, 0x43, 0x4B, 0x59, 0x00, 0x01][(index - 5) % 8], // unique ID
            0xAB if index >= 4 => 0x17,                               // release power-down / device ID
            0x90 if index >= 4 => [0xEF, 0x17][(index - 4) % 2],      // manufacturer/device ID
            _ => 0xFF,
        }
    }
}

impl XipQmi {
    /// Create the block / 创建寄存器块
    #[must_use]
    pub fn new() -> Self {
        Self {
            regs: RegisterFile::new(map::DEVICE_WINDOW_SIZE),
            cmd: Vec::new(),
            rx: VecDeque::new(),
        }
    }
}

impl Default for XipQmi {
    fn default() -> Self {
        Self::new()
    }
}

impl MmioDevice for XipQmi {
    fn name(&self) -> &str {
        "XIP_QMI"
    }

    fn window(&self) -> MmioWindow {
        MmioWindow::new(map::XIP_QMI_BASE, map::DEVICE_WINDOW_SIZE)
    }

    fn read32(&mut self, offset: u32) -> Option<u32> {
        match offset {
            DIRECT_CSR => {
                let stored = self.regs.read(offset)? & !CSR_STATUS_MASK;
                let level = (self.rx.len().min(4) as u32) << 18;
                let mut v = stored | CSR_TXEMPTY | level;
                if self.rx.is_empty() {
                    v |= CSR_RXEMPTY;
                }
                if self.rx.len() >= 4 {
                    v |= CSR_RXFULL;
                }
                Some(v)
            }
            DIRECT_RX => Some(self.rx.pop_front().unwrap_or(0)),
            _ => self.regs.read(offset),
        }
    }

    fn write32(&mut self, offset: u32, value: u32) -> bool {
        match offset {
            DIRECT_CSR => {
                let was = self.regs.read(offset).unwrap_or(0) & CSR_ASSERT_CS0N;
                if was != 0 && value & CSR_ASSERT_CS0N == 0 {
                    // Chip select released: transaction over.
                    self.cmd.clear();
                }
                if value & 1 == 0 {
                    self.rx.clear();
                }
                self.regs.write(offset, value & !CSR_STATUS_MASK)
            }
            DIRECT_TX => {
                let bytes: &[u8] = &if value & TX_DWIDTH != 0 {
                    vec![(value >> 8) as u8, value as u8]
                } else {
                    vec![value as u8]
                };
                let mut resp = 0u32;
                for &b in bytes {
                    resp = (resp << 8) | u32::from(self.spi_byte(b));
                }
                if value & TX_NOPUSH == 0 {
                    self.rx.push_back(resp);
                }
                true
            }
            _ => self.regs.write(offset, value),
        }
    }

    fn reset(&mut self) {
        self.regs.reset();
        self.cmd.clear();
        self.rx.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_register_round_trips() {
        // `flash_exit_xip` 计算出的时序值写入 M0 时序寄存器后应可回读。
        // The timing value computed by `flash_exit_xip` must read back.
        let mut qmi = XipQmi::new();
        assert!(qmi.write32(0x0C, 0x4000_0202));
        assert_eq!(qmi.read32(0x0C), Some(0x4000_0202));
    }

    #[test]
    fn direct_mode_reads_the_jedec_id() {
        // PicoDucky: pico-sdk `flash_do_cmd` (CircuitPython sizes CIRCUITPY from it).
        let mut qmi = XipQmi::new();
        qmi.write32(DIRECT_CSR, 1 | CSR_ASSERT_CS0N);
        let mut got = Vec::new();
        for b in [0x9F, 0, 0, 0] {
            qmi.write32(DIRECT_TX, b);
            got.push(qmi.read32(DIRECT_RX).unwrap() as u8);
        }
        assert_eq!(got, vec![0xFF, 0xEF, 0x40, 0x18]);
        assert_ne!(qmi.read32(DIRECT_CSR).unwrap() & CSR_RXEMPTY, 0);
        qmi.write32(DIRECT_CSR, 0);
    }

    #[test]
    fn reset_clears_the_registers() {
        let mut qmi = XipQmi::new();
        assert!(qmi.write32(0x0C, 0xDEAD_BEEF));
        qmi.reset();
        assert_eq!(qmi.read32(0x0C), Some(0));
    }
}
