# CircuitPython examples

Examples for the PicoDucky running CircuitPython 10.3.1 in the emulator (or on the real board).

| Example | What it does |
| --- | --- |
| `01_rgb_leds` | Cycles colours on both RGB LEDs (from the PicoDucky docs) |
| `02_button_notepad` | Button opens Run (Win+R), launches Notepad and types a message (from the PicoDucky docs) |
| `03_rainbow_fade` | Smooth PWM rainbow on both LEDs; hold the button to speed up |
| `04_mouse_jiggler` | Button toggles a mouse jiggler; LED0 green while active |
| `05_media_remote` | Single press play/pause, double press next track, long press mute |
| `06_caps_lock_mirror` | LED1 mirrors the computer's Caps Lock light |
| `08_boot_py_stealth` | `boot.py` hides CIRCUITPY and renames the device unless the button is held |
| `09_serial_to_keyboard` | Lines typed in the Serial tab are typed on the computer |

> These examples send real keystrokes and mouse input to your computer once the board is plugged in.

## Running an example

1. Flash the bundled CircuitPython firmware.
2. Copy the example's `code.py` (and `boot.py` if it has one) plus the whole `lib/` folder to
   the root of the board:
   - **Over USB:** plug in, then copy the files onto the `CIRCUITPY` drive like on real hardware.
   - **In the app:** use **Copy files…** (or **Examples…**), which writes the files straight into the
     CircuitPython drive in flash and resets the board. Use this under WSL, where the drive is not
     visible in Windows.
3. The board restarts and runs `code.py`. Open the **Serial** tab for the REPL and `print()` output.

`boot.py` only runs after a hard reset, so press **Reset** after changing it.

## Libraries

`lib/` holds the Adafruit libraries the examples use: `adafruit_hid`, `adafruit_rgbled`,
`adafruit_debouncer` and `adafruit_ticks` (MIT; licenses in `licenses/`).
