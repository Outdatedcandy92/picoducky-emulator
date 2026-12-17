# PicoDucky Emulator

A desktop app (Rust + egui) that emulates the **PicoDucky V2.2** RP2350A USB stick
([outdatedcandy92/picoducky](https://github.com/outdatedcandy92/picoducky)).
It runs **unmodified RP2350 firmware** (`.uf2` / `.elf`): CircuitPython, MicroPython, and
pico-sdk/TinyUSB C programs.

The emulated chip's USB controller is exported to your computer over USB/IP, so your OS sees a
**real USB device**: HID keyboards and mice type into real apps, CDC serial shows up as
`/dev/ttyACM0` or `COMx`, CircuitPython's `CIRCUITPY` appears as a real USB drive, and UVC firmware
appears as a real webcam. Nothing on the PC side is simulated.

> **Warning:** keystrokes and mouse movements go to **your real computer**, exactly like the
> physical PicoDucky. The board starts **unplugged**; you choose when to plug it in. Read a
> payload before you run it.

## Quick start

### Install or update

#### macOS / Linux

```sh
curl -fsSL https://raw.githubusercontent.com/Outdatedcandy92/picoducky-emulator/main/scripts/install.sh | sh && export PATH="$HOME/.local/bin:$PATH"
```

#### Windows x64

in PowerShell:

```powershell
irm https://raw.githubusercontent.com/Outdatedcandy92/picoducky-emulator/main/scripts/install.ps1 | iex
```

Install [usbip-win2](https://github.com/vadimgrn/usbip-win2/releases) separately for real USB.
The installer does not install drivers or request administrator rights.

When you plug in, the app runs `usbip.exe attach -r 127.0.0.1 -b 1-1`.

### First run

```sh
picoducky-emu
```

#### Platform setup

**Linux:** runtime needs OpenGL (Mesa), Wayland or X11 (`libxkbcommon-x11` for X11),
and libudev. Real USB needs the `vhci-hcd` kernel module. 

**WSL:**

Under WSL the device attaches to **WSL's Linux kernel**, not to Windows. That is fine for serial
and testing, but to type into Windows apps use the Windows build. The CIRCUITPY drive is not
visible in Windows from WSL; use **Copy files...** / **Examples...** in the app instead (see below).

**macOS:** the installer also installs the signed, notarized `usbip.app` from
[usbip-macos](https://github.com/karstx/usbip-macos/releases) into `~/Applications` if no
client is installed there or in `/Applications`.

The emulator starts the client's CLI and stops it on unplug or exit. A firmware reset
starts a fresh attachment when ready. Restart the emulator if you installed the client
after launching it. Do not attach the same device from the client's menu bar app simultaneously.

This integration is experimental; see [Tested](#tested). Isochronous webcams/audio are
unsupported by usbip-macos; UVC firmware must use bulk streaming.
The USB inspector's OS-device list is currently Linux-only; the serial console uses macOS
serial-port discovery.

### Uninstall


Uninstall removes the emulator executable and the PATH line or user PATH entry the installer
added. Symlinked profiles are left for you to edit.
Saved firmware and files remain in `~/.picoducky-emu` (Windows: `%APPDATA%\PicoDuckyEmulator`).
USB/IP clients and drivers are shared dependencies and are not removed.

#### macOS / Linux

```sh
curl -fsSL https://raw.githubusercontent.com/Outdatedcandy92/picoducky-emulator/main/scripts/uninstall.sh | sh
```

#### Windows

in PowerShell:

```powershell
irm https://raw.githubusercontent.com/Outdatedcandy92/picoducky-emulator/main/scripts/uninstall.ps1 | iex
```


## Using it

### The board

| Part | Wiring | In the app |
| --- | --- | --- |
| User button | GP11 to GND (use a pull-up) | Click/hold; **Space** also holds; right-click latches |
| LED1 (RGB) | GP12 / GP13 / GP14, common-anode (active-low) | Glows on the board render (time-averaged PWM) |
| LED0 (RGB) | GP19 / GP20 / GP21, common-anode (active-low) | Same |
| B (BOOT) | BOOTSEL | Hold **B** + **Reset** to enter BOOTSEL mode, then flash a `.uf2` |

Toolbar: **Pause**, **Reset**, **Flash .uf2...**, and the **Plug into PC** switch. You can also drag
and drop a `.uf2` onto the window. **Erase flash** wipes it, like `flash_nuke`.

Inspector tabs:

- **USB**: device descriptors, interfaces, what the OS created (e.g. `/dev/ttyACM0`, a disk, a
  camera) and traffic stats.
- **Serial**: opens the OS serial port the board created, with Ctrl-C / Ctrl-D buttons for the
  CircuitPython REPL.
- **Pins**: GP0–GP29 drive state (HIGH / LOW / PWM %).
- **Log**: emulator messages.

The UI follows your system light/dark setting (override with `PICODUCKY_THEME=light|dark`).

### Getting code onto it

- **CircuitPython:** flash the bundled CircuitPython, plug in, and copy `code.py` (and `lib/`) onto
  the `CIRCUITPY` drive like on real hardware. Or use **Copy files...** (or **Examples...**), which writes files
  directly into the CircuitPython FAT drive in flash and resets the board (handy in WSL).
- **Other firmware:** **Flash .uf2...**, drag and drop, or pass it on the command line. The RP2350
  bootloader drive (`RPI-RP2`) is not emulated, so use these instead.

Flash persists between runs in `~/.picoducky-emu/flash.bin` (Windows: `%APPDATA%\PicoDuckyEmulator`).

### Command line

```
picoducky-emu [firmware.uf2] [--connect] [--data DIR]
```

- `--connect` plugs the board in at startup; `--data DIR` changes where flash is stored.
- `PICODUCKY_THEME=light|dark` forces a theme; `PD_USB_TRACE=1` logs every URB to stderr.

### Examples

- [`examples/circuitpython/`](examples/circuitpython/): `01_rgb_leds`, `02_button_notepad` (from
  the PicoDucky docs), `03_rainbow_fade`, `04_mouse_jiggler`, `05_media_remote`,
  `06_caps_lock_mirror`, `08_boot_py_stealth`, `09_serial_to_keyboard`, plus a `lib/` with the
  Adafruit libraries they need. Copy an example's `code.py` plus `lib/` onto CIRCUITPY.
- [`examples/c/picoducky_demo/`](examples/c/picoducky_demo/): pico-sdk demo (rainbow LED1, LED0
  green/blue on button, button types "Hello from PicoDucky!", logs over USB serial). Build with:

  ```sh
  export PICO_SDK_PATH=/path/to/pico-sdk
  cmake -S examples/c/picoducky_demo -B build -G Ninja -DPICO_BOARD=pico2
  ninja -C build
  ```

## How it works

```
 firmware (.uf2/.elf)
        |
        v
 emulated RP2350 (CPU + peripherals, from rp2350-rs)
        |  GPIO --> board render (button, LEDs)
        v
 USB controller model (device side)
        |
        v
 USB/IP server  127.0.0.1:3240, busid 1-1, full speed
        |
        v
 OS USB/IP client: Linux vhci_hcd | Windows usbip-win2 | macOS usbip-macos
        |
        v
 real OS drivers: usbhid, cdc_acm, usb-storage, uvcvideo ...
```

The CPU/peripheral core is vendored from [rp2350-rs](https://github.com/Czlz/rp2350-rs)
(commit `8643345`) in `third_party/rp2350-rs`, with PicoDucky patches:

- ROM writes are ignored like on silicon (TinyUSB writes the EP0 NULL `endpoint_control`).
- ROM `flash_range_erase` erased up to 64 KiB too much; fixed to exact 4 KiB sectors.
- USB controller: per-buffer `BUFF_STATUS` / `BUFF_CPU_SHOULD_HANDLE` completion queue (fixes
  multi-packet bulk IN with newer TinyUSB, e.g. CircuitPython mass storage).
- BOOTSEL modelled on QSPI_SS in SIO `GPIO_HI_IN`.
- QMI direct-mode SPI flash answering JEDEC ID (W25Q128, 16 MiB); persistent flash image.
- Isochronous packets up to 1023 bytes.
- Cycles-per-instruction timing knob.

The workspace: `crates/picoducky` (the app), `crates/pd-emu` (RP2350 machine + USB/IP device), and the rp2350-rs
crates. `legacy-python/` holds the old Python "virtual PC" prototype (superseded).

## Timing

The interpreter runs roughly 20–30 million instructions per second. **Real-time timing** (the
default) adaptively charges extra clock cycles per executed instruction so timers, delays, LED
animations and USB timing match the wall clock. CPU-heavy code still runs slower than real
hardware. The status bar shows `Timing: real-time (CPI x)`; click it to switch to cycle-accurate.

## Hacking

Build and run:

```sh
cargo build --release -p picoducky;./target/release/picoducky-emu
```

Tests:

```sh
cargo test --release -p pd-emu -p rp2350-usb -p rp2350-bootrom
```

- Rust stable 1.95 or newer (required by the GUI dependencies).
- Linux runtime: OpenGL (Mesa) plus Wayland or X11 (`libxkbcommon-x11` for X11).
- Windows: build natively with MSVC, or cross-compile for `x86_64-pc-windows-gnullvm` (llvm-mingw).
- macOS: build natively; real USB needs the separately installed signed `usbip.app`.

For mac source builds, install just the client with:

```sh
sh scripts/install-usbip-macos.sh
```

Optional macOS integration tests:

```sh
cargo test -p picoducky --test macos_usb -- --ignored --nocapture
```

After committing and pushing the release changes, publish a version tag, for example:

```sh
git tag v0.2.0
git push origin v0.2.0
```

Run installer checks locally:

```sh
sh scripts/tests/installers.sh
```

On Windows:

```powershell
& ./scripts/tests/installers.ps1
```

## Tested

Verified on Linux (WSL2, kernel 6.18) over real USB/IP:

| Firmware | Result |
| --- | --- |
| TinyUSB `hid_composite` | Kernel bound `usbhid`: keyboard, mouse, gamepad |
| TinyUSB `cdc_msc` | `/dev/ttyACM0` + 8 KiB disk |
| TinyUSB `video_capture` | `uvcvideo` bound; streamed isochronous 128x96 YUY2 colour-bar frames |
| CircuitPython 10.3.1 | REPL over `/dev/ttyACM0`, 1 MiB CIRCUITPY disk, HID reports; the docs example typed `[WIN+r]notepad⏎Hello from PicoDucky!⏎` |
| Bundled pico-sdk demo | Rainbow LED1, LED0 green/blue on button, button types "Hello from PicoDucky!", serial logs |

Verified on macOS 27.2 (Apple Silicon) with usbip-macos 0.1.0:

| Firmware | Result |
| --- | --- |
| CircuitPython 10.3.1 | REPL over CDC serial; 8 KiB file on the mounted CIRCUITPY drive read back from macOS and the firmware; HID mouse moved the pointer; firmware reset and unplug/replug reattached |
| TinyUSB `video_capture` (bulk streaming) | Enumerated as a camera (UVCAssistant bound) |

## Limitations

- USB full speed only.
- The RP2350 bootloader USB drive (`RPI-RP2`) is not emulated; use **Flash .uf2...** instead.
- No TrustZone / MPU.
- PIO timing is approximate.
- Wi-Fi / Bluetooth do not apply (the board has neither).
- macOS testing is limited to the checks above; the Windows path remains untested.
- macOS USB/IP does not support isochronous webcams/audio; the OS-device inspector is Linux-only.

## Credits and licenses

- [rp2350-rs](https://github.com/Czlz/rp2350-rs): MIT / Apache-2.0 (`third_party/rp2350-rs`).
- [CircuitPython](https://circuitpython.org/): MIT (bundled firmware).
- [TinyUSB](https://github.com/hathach/tinyusb): MIT.
- Adafruit CircuitPython libraries (HID, RGBLED, Debouncer, Ticks): MIT, licenses in
  `examples/circuitpython/licenses/`.
- Inter and JetBrains Mono fonts: SIL Open Font License, in `crates/picoducky/assets/`.
- PicoDucky hardware: [outdatedcandy92/picoducky](https://github.com/outdatedcandy92/picoducky).
