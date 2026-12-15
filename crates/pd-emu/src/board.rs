//! PicoDucky V2.2 board wiring on top of the RP2350 machine.
//!
//! * GP11  - user button to GND (firmware enables the pull-up; pressed = low)
//! * GP12/13/14 - LED1 red/green/blue, common anode: a channel lights when its
//!   pin is driven LOW
//! * GP19/20/21 - LED0 red/green/blue, same wiring
//! * BOOT ("B") - BOOTSEL, sampled by the boot ROM at reset

use rp2350_cli::run::Machine;

pub const BUTTON_PIN: u32 = 11;
pub const LED1_PINS: [u32; 3] = [12, 13, 14];
pub const LED0_PINS: [u32; 3] = [19, 20, 21];

const IO_BANK0_BASE: u32 = 0x4002_8000;
const SIO_BASE: u32 = 0xD000_0000;
const PWM_BASE: u32 = 0x400A_8000;
const FUNCSEL_PWM: u32 = 4;
const FUNCSEL_SIO: u32 = 5;

/// How a pin is currently being driven, as seen from outside the chip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PinDrive {
    /// Not driven (input / unused / other peripheral).
    Floating,
    /// Driven by SIO (digitalio): level.
    Digital(bool),
    /// Driven by PWM: fraction of time the pin is high (0.0..=1.0).
    Pwm(f32),
}

impl PinDrive {
    /// Fraction of time the pin is high, or `None` when not driven.
    #[must_use]
    pub fn high_fraction(self) -> Option<f32> {
        match self {
            Self::Floating => None,
            Self::Digital(h) => Some(if h { 1.0 } else { 0.0 }),
            Self::Pwm(f) => Some(f),
        }
    }
}

fn read32(m: &mut Machine, addr: u32) -> u32 {
    let b = m.read_block(addr, 4);
    if b.len() == 4 {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        0
    }
}

/// Read the drive state of `pins` (all in bank 0, < 32).
pub fn sample_pins(m: &mut Machine, pins: &[u32]) -> Vec<PinDrive> {
    let gpio_out = read32(m, SIO_BASE + 0x10);
    let gpio_oe = read32(m, SIO_BASE + 0x30);
    pins.iter()
        .map(|&pin| {
            let ctrl = read32(m, IO_BANK0_BASE + pin * 8 + 4);
            let funcsel = ctrl & 0x1F;
            let outover = (ctrl >> 12) & 3;
            let oeover = (ctrl >> 14) & 3;
            let (mut oe, level): (bool, f32) = match funcsel {
                FUNCSEL_SIO => (
                    gpio_oe & (1 << pin) != 0,
                    if gpio_out & (1 << pin) != 0 { 1.0 } else { 0.0 },
                ),
                FUNCSEL_PWM => {
                    let slice = (pin >> 1) & 7;
                    let base = PWM_BASE + slice * 0x14;
                    let csr = read32(m, base);
                    let cc = read32(m, base + 0x0C);
                    let top = read32(m, base + 0x10) & 0xFFFF;
                    let chan_b = pin & 1 == 1;
                    let level = if chan_b { cc >> 16 } else { cc & 0xFFFF };
                    let inv = csr & if chan_b { 8 } else { 4 } != 0;
                    let enabled = csr & 1 != 0;
                    let mut duty = if enabled {
                        (level as f32 / (top as f32 + 1.0)).clamp(0.0, 1.0)
                    } else {
                        // A disabled slice holds its output low.
                        0.0
                    };
                    if inv {
                        duty = 1.0 - duty;
                    }
                    (true, duty)
                }
                _ => (false, 0.0),
            };
            oe = match oeover {
                1 => !oe,
                2 => false,
                3 => true,
                _ => oe,
            };
            let level = match outover {
                1 => 1.0 - level,
                2 => 0.0,
                3 => 1.0,
                _ => level,
            };
            if !oe {
                PinDrive::Floating
            } else if funcsel == FUNCSEL_PWM && outover == 0 {
                PinDrive::Pwm(level)
            } else {
                PinDrive::Digital(level >= 0.5)
            }
        })
        .collect()
}

/// Brightness (0..=1) of each colour channel of both LEDs: `[LED1, LED0]`,
/// each `[r, g, b]`. Common anode: light = fraction of time the pin is low.
pub fn sample_leds(m: &mut Machine) -> [[f32; 3]; 2] {
    let mut pins = Vec::with_capacity(6);
    pins.extend_from_slice(&LED1_PINS);
    pins.extend_from_slice(&LED0_PINS);
    let drive = sample_pins(m, &pins);
    let mut out = [[0.0f32; 3]; 2];
    for (i, d) in drive.iter().enumerate() {
        out[i / 3][i % 3] = d.high_fraction().map_or(0.0, |h| 1.0 - h);
    }
    out
}

/// GPIO summary for the pins view: (pin, drive) for GP0..GP29.
pub fn sample_all(m: &mut Machine) -> Vec<PinDrive> {
    let pins: Vec<u32> = (0..30).collect();
    sample_pins(m, &pins)
}

#[must_use]
pub fn pin_label(pin: u32) -> &'static str {
    match pin {
        11 => "Button",
        12 => "LED1 red",
        13 => "LED1 green",
        14 => "LED1 blue",
        19 => "LED0 red",
        20 => "LED0 green",
        21 => "LED0 blue",
        _ => "",
    }
}
