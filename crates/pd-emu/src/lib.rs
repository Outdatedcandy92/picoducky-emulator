//! PicoDucky emulator core.
//!
//! Runs unmodified RP2350 firmware (any `.uf2`: CircuitPython, MicroPython,
//! pico-sdk / TinyUSB programs...) on an emulated RP2350 and presents the
//! chip's USB controller to the computer as a *real* USB device over USB/IP.

pub mod attach;
pub mod board;
pub mod circuitpy;
pub mod hostinfo;
pub mod runner;
pub mod usbdev;
pub mod usbip;

pub use runner::{Cmd, Emulator, LogKind, RunState, Shared, UsbPhase};
