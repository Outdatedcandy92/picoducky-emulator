# PicoDucky Emulator

Test [PicoDucky](https://github.com/outdatedcandy92/picoducky) code without owning a PicoDucky.

Open your `code.py`, your whole `CIRCUITPY` folder, or a DuckyScript `payload.dd`. You get a
top-down view of the board with working RGB LEDs and a clickable button, plus a **virtual PC**
that receives the board's USB HID reports. Keystrokes, shortcuts, mouse movement and media keys
happen on its screen, and every report is decoded in a log.

## Run it

Needs Python 3.11+ with Tkinter (included in the python.org installers for Windows and macOS;
on Debian/Ubuntu run `sudo apt install python3-tk`). There are no other dependencies.

```bash
python -m picoducky_emu                    # opens a default workspace in ~/.picoducky-emu/CIRCUITPY
python -m picoducky_emu path/to/code.py    # or a .dd payload, or a CIRCUITPY folder
# or install it:  pip install .   then run: picoducky-emu
```

## What gets emulated

PicoDucky users program the board with **CircuitPython** (Raspberry Pi Pico 2 build).
The emulator runs your code against a faithful re-implementation of that API, wired like the
real board:

| Pin | Function |
| --- | --- |
| GP11 | programmable button to GND (use `Pull.UP`, pressed reads `False`) |
| GP12 / GP13 / GP14 | LED1 red / green / blue, common anode (**LOW = on**, so use `invert_pwm=True`) |
| GP19 / GP20 / GP21 | LED0 red / green / blue, common anode |
| B | BOOTSEL. Click it to "hold" it, then press Reset to see the board enter the ROM bootloader |

Modules: `board`, `digitalio`, `pwmio`, `microcontroller`, `time`, `usb_hid`, `usb_cdc`,
`usb_midi`, `storage`, `supervisor`, `keypad`, `rainbowio`, `rtc`, `os`, `sys`, `gc`,
`micropython`, `traceback`. The libraries `adafruit_hid`, `adafruit_rgbled`,
`adafruit_debouncer` and `adafruit_ticks` are built in, so you don't need copies in `lib/`.
Other pure-Python `.py` libraries in `lib/` load normally. Compiled `.mpy` files can't run, so
use the `.py` versions from the Adafruit bundle.

It behaves like the real thing, including the gotchas:

- **CIRCUITPY workflow**: saving any file auto-reloads `code.py`. Edit in the built-in editor or
  in your own. `boot.py` only runs after a hard reset (Reset button), and `usb_hid.enable()`,
  `storage.disable_usb_drive()`, `usb_cdc.disable()` and `supervisor.set_usb_identification()`
  only work there. The USB tab shows the resulting device.
- **Serial console**: `print()`, `input()`, CircuitPython-style tracebacks,
  "Code done running", the REPL, Ctrl+C / Ctrl+D, and `usb_cdc.data`.
- **Errors match the device**: pin conflicts (`GP12 in use`), the read-only filesystem
  (`OSError 30` unless `boot.py` remounts it), `sys`/`os` rooted at the CIRCUITPY folder,
  CPython-only modules unavailable, the clock starting at 2000-01-01, and more.
- **Realistic host timing**: the virtual PC takes time to open Run, Notepad, Terminal and so on.
  If your payload types before the window exists, those keystrokes are **lost** and the log says
  so. Switch App launch speed to *Slow PC* to stress-test your delays.
- **Host OS**: Windows (Win+R, Start search, Ctrl+Shift+Enter → UAC prompt, Alt+F4…), macOS
  (Cmd+Space Spotlight…) and Linux (Ctrl+Alt+T, Alt+F2…). Commands typed into a terminal are
  **recorded, never executed**.
- **Keyboard LEDs**: toggle Caps/Num/Scroll Lock on the virtual PC and `Keyboard.led_on()` sees it.

## DuckyScript

`payload.dd` (or any `.dd` file) runs through a built-in DuckyScript 1.0 interpreter: `REM`,
`REM_BLOCK`, `DELAY`, `DEFAULT_DELAY`, `STRING`, `STRINGLN` (including blocks), key combos,
`REPEAT`, `HOLD`/`RELEASE`, `PRINT`, plus `LED_R`/`LED_G`/`LED_OFF` (LED1) and
`WAIT_FOR_BUTTON_PRESS` (GP11). DuckyScript 3.0 logic (`VAR`, `IF`, `WHILE`, functions) isn't
supported yet.

## Limitations

This is a CircuitPython-level emulator, not an instruction-level RP2350 (Cortex-M33) emulator.
It can't run `.uf2` firmware images built with the C/C++ Pico SDK, such as PicoFIDO or the USB
webcam (UVC) project, and PIO, timing-exact code and USB classes other than HID/CDC/MSC
aren't emulated. Your code runs as normal Python on your computer, so only open code you trust.

## Tests

```bash
pip install pytest
python -m pytest
```
