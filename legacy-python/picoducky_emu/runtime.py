"""The emulator core: runs boot.py / code.py against the CircuitPython shims.

Threading model: the GUI (or a test) owns the :class:`Emulator` and calls its
control methods plus :meth:`Emulator.poll` periodically. Emulated code runs on
one worker thread per run, bound to a :class:`Session`. Killing a run marks the
session dead, wakes any sleep, and raises StopRun into the thread.
"""
from __future__ import annotations

import builtins
import codeop
import ctypes
import importlib
import queue
import sys
import threading
import time
import tomllib
import traceback
import types
from pathlib import Path

from . import ducky
from .hardware import Hardware
from .host import VirtualHost
from .shims import _ctx
from .shims._ctx import StopRun

HID_POLL_INTERVAL = 0.008   # CircuitPython's HID endpoints are polled every 8 ms

SHIMS = {
    "board": "board", "digitalio": "digitalio", "pwmio": "pwmio", "microcontroller": "microcontroller",
    "time": "time_", "usb_hid": "usb_hid", "usb_cdc": "usb_cdc", "usb_midi": "usb_midi",
    "storage": "storage", "supervisor": "supervisor", "keypad": "keypad", "rainbowio": "rainbowio",
    "rtc": "rtc", "os": "os_", "sys": "sys_", "gc": "gc_", "micropython": "micropython_",
    "traceback": "traceback_", "adafruit_hid": "adafruit_hid", "adafruit_rgbled": "adafruit_rgbled",
    "adafruit_debouncer": "adafruit_debouncer", "adafruit_ticks": "adafruit_ticks",
}
# Real CPython modules that behave the same as (or are a superset of) CircuitPython's.
STDLIB_OK = {"array", "binascii", "collections", "errno", "io", "json", "math", "random", "re",
             "struct", "hashlib", "zlib", "asyncio", "typing", "__future__", "select", "builtins"}
UNSUPPORTED = {
    "busio": "the PicoDucky doesn't break out I2C/SPI/UART pins",
    "bitbangio": "the PicoDucky doesn't break out I2C/SPI pins",
    "analogio": "the PicoDucky has no analog inputs wired up",
    "audiopwmio": "the PicoDucky has no speaker", "audiobusio": "the PicoDucky has no speaker",
    "audiocore": "the PicoDucky has no speaker", "audiomixer": "the PicoDucky has no speaker",
    "displayio": "the PicoDucky has no display", "terminalio": "the PicoDucky has no display",
    "neopixel": "the PicoDucky's LEDs are plain RGB LEDs, use adafruit_rgbled or pwmio",
    "neopixel_write": "the PicoDucky's LEDs are plain RGB LEDs, use adafruit_rgbled or pwmio",
    "rp2pio": "PIO isn't emulated", "adafruit_pioasm": "PIO isn't emulated",
    "wifi": "the RP2350 on the PicoDucky has no WiFi", "socketpool": "the PicoDucky has no network",
    "ssl": "the PicoDucky has no network", "adafruit_requests": "the PicoDucky has no network",
    "countio": "not emulated", "rotaryio": "not emulated", "pulseio": "not emulated",
    "touchio": "not emulated", "alarm": "deep sleep isn't emulated", "watchdog": "not emulated",
    "usb_host": "USB host mode isn't emulated", "usb": "USB host mode isn't emulated",
}
NOT_IN_CIRCUITPYTHON = {"threading", "_thread", "subprocess", "socket", "ctypes", "multiprocessing",
                        "shutil", "pathlib", "tkinter", "pickle", "string", "itertools", "functools"}
CODE_FILES = ("code.txt", "code.py", "main.txt", "main.py")


# --------------------------------------------------------------------------- project
class Project:
    """A folder that plays the role of the CIRCUITPY drive."""

    def __init__(self, root, code_file=None):
        self.root = Path(root).resolve()
        self.code_file = Path(code_file).resolve() if code_file else None

    def code_path(self):
        if self.code_file and self.code_file.exists():
            return self.code_file
        for name in CODE_FILES:
            p = self.root / name
            if p.is_file():
                return p
        p = self.root / "payload.dd"
        return p if p.is_file() else None

    def boot_path(self):
        for name in ("boot.py", "boot.txt"):
            p = self.root / name
            if p.is_file():
                return p
        return None

    def is_ducky(self, path):
        path = Path(path)
        if path.suffix.lower() == ".dd":
            return True
        if path.suffix.lower() == ".txt" and path.name not in CODE_FILES + ("boot.txt",):
            try:
                return ducky.looks_like_ducky(path.read_text(encoding="utf-8", errors="replace"))
            except OSError:
                return False
        return False

    def editable_files(self):
        files = []
        try:
            for p in sorted(self.root.iterdir()):
                if p.is_file() and p.suffix.lower() in (".py", ".txt", ".dd", ".toml") and not p.name.startswith("."):
                    files.append(p)
        except OSError:
            pass
        if self.code_file and self.code_file not in files:
            files.insert(0, self.code_file)
        return files

    def snapshot(self):
        """mtimes of the files that trigger auto-reload (top level + lib/)."""
        snap = {}
        exts = (".py", ".txt", ".dd", ".toml", ".json", ".mpy")
        try:
            for p in self.root.iterdir():
                if p.is_file() and p.suffix.lower() in exts:
                    snap[str(p)] = p.stat().st_mtime_ns
            lib = self.root / "lib"
            if lib.is_dir():
                count = 0
                for p in lib.rglob("*"):
                    if p.is_file() and p.suffix.lower() in exts:
                        snap[str(p)] = p.stat().st_mtime_ns
                        count += 1
                        if count > 2000:
                            break
        except OSError:
            pass
        if self.code_file and self.code_file.exists():
            snap[str(self.code_file)] = self.code_file.stat().st_mtime_ns
        return snap


class UsbConfig:
    """What boot.py configured; reset on every hard reset."""

    def __init__(self):
        from .shims import usb_hid
        self.hid_enabled = True
        self.hid_devices = usb_hid.DEFAULT_DEVICES
        self.hid_boot_device = 0
        self.hid_interface_name = "CircuitPython HID"
        self.cdc_console = True
        self.cdc_data = False
        self.msc_enabled = True
        self.midi_enabled = True
        self.fs_writable = False
        self.manufacturer = "Raspberry Pi"
        self.product = "Pico 2"
        self.vid = None
        self.pid = None


# --------------------------------------------------------------------------- import hook
class Importer:
    """``__import__`` replacement used by emulated code.

    Order matches CircuitPython's sys.path ('', '/', '.frozen', '/lib'):
    project root, emulated built-in modules, /lib, then allow-listed stdlib.
    """

    def __init__(self, session):
        self.session = session
        self.root = session.root
        self.modules = {}
        self.kinds = {}

    def __call__(self, name, globals=None, locals=None, fromlist=(), level=0):
        if level:
            package = (globals or {}).get("__package__") or ""
            if not package:
                raise ImportError("attempted relative import with no known parent package")
            bits = package.split(".")
            if level - 1 >= len(bits):
                raise ImportError("attempted relative import beyond top-level package")
            base = ".".join(bits[: len(bits) - (level - 1)])
            fullname = "%s.%s" % (base, name) if name else base
        else:
            fullname = name
        module = self.load(fullname)
        if fromlist:
            for item in fromlist:
                if item == "*" or hasattr(module, item):
                    continue
                if hasattr(module, "__path__"):
                    try:
                        self.load("%s.%s" % (fullname, item))
                    except ImportError:
                        pass
            return module
        if level:
            return module
        return self.modules[fullname.partition(".")[0]]

    def load(self, fullname):
        if fullname in self.modules:
            return self.modules[fullname]
        if "." in fullname:
            parent_name, _, child = fullname.rpartition(".")
            parent = self.load(parent_name)
            kind = self.kinds[parent_name]
            if kind == "user":
                paths = getattr(parent, "__path__", None)
                module = self._load_user(fullname, [Path(p) for p in paths]) if paths else None
                if module is None:
                    raise ImportError("no module named '%s'" % fullname)
            else:
                try:
                    module = importlib.import_module("%s.%s" % (parent.__name__, child))
                except ModuleNotFoundError:
                    raise ImportError("no module named '%s'" % fullname) from None
                self._register(fullname, module, kind)
            setattr(parent, child, module)
            return module

        module = self._load_user(fullname, [self.root])
        if module is not None:
            return module
        if fullname in SHIMS:
            module = importlib.import_module("picoducky_emu.shims." + SHIMS[fullname])
            self._register(fullname, module, "shim")
            return module
        module = self._load_user(fullname, [self.root / "lib"])
        if module is not None:
            return module
        if fullname in STDLIB_OK:
            module = importlib.import_module(fullname)
            self._register(fullname, module, "std")
            return module
        if fullname in UNSUPPORTED:
            raise ImportError("no module named '%s' (emulator: %s)" % (fullname, UNSUPPORTED[fullname]))
        for base in (self.root, self.root / "lib"):
            if (base / (fullname + ".mpy")).exists() or (base / fullname).is_dir():
                raise ImportError(
                    "no module named '%s' (emulator: found a compiled .mpy library; the emulator "
                    "can only run .py source -- copy the .py version from the Adafruit bundle's "
                    "py/ download into lib/)" % fullname)
        if fullname in NOT_IN_CIRCUITPYTHON:
            raise ImportError("no module named '%s' (it isn't part of CircuitPython)" % fullname)
        raise ImportError("no module named '%s'" % fullname)

    def _register(self, fullname, module, kind):
        self.modules[fullname] = module
        self.kinds[fullname] = kind

    def _load_user(self, fullname, paths):
        child = fullname.rpartition(".")[2]
        for base in paths:
            file = base / (child + ".py")
            pkg = base / child
            if file.is_file():
                return self._exec_module(fullname, file, None)
            if pkg.is_dir() and ((pkg / "__init__.py").is_file() or any(pkg.glob("*.py"))):
                return self._exec_module(fullname, pkg / "__init__.py", pkg)
        return None

    def _exec_module(self, fullname, file, package_dir):
        module = types.ModuleType(fullname)
        module.__file__ = str(file)
        module.__builtins__ = self.session.builtins
        if package_dir is not None:
            module.__path__ = [str(package_dir)]
            module.__package__ = fullname
        else:
            module.__package__ = fullname.rpartition(".")[0]
        self._register(fullname, module, "user")
        try:
            if file.is_file():
                source = file.read_text(encoding="utf-8")
                exec(compile(source, str(file), "exec"), module.__dict__)
        except BaseException:
            self.modules.pop(fullname, None)
            self.kinds.pop(fullname, None)
            raise
        return module


# --------------------------------------------------------------------------- session
class Session:
    """State for one run of the emulated code (one worker thread)."""

    def __init__(self, emu, phase):
        self.emu = emu
        self.hw = emu.hw
        self.host = emu.host
        self.root = emu.project.root
        self.phase = phase
        self.claims = {}
        self.pwm_slices = {}
        self.wake = threading.Event()
        self.signal = None
        self.dead = False
        self.in_user = False
        self.blocked = False
        self.parked = False
        self._stop_hits = 0
        self.thread = None
        self.repl_globals = None
        self._settings = None
        self.importer = Importer(self)
        self.builtins = self._make_builtins()

    # -- control --------------------------------------------------------------
    def stopped(self):
        """Raise StopRun; if user code keeps swallowing it (bare except), park the thread."""
        self._stop_hits += 1
        if self._stop_hits > 3:
            self.parked = True
            threading.Event().wait()  # never set: the abandoned thread sleeps forever, using no CPU
        raise StopRun()

    def check(self):
        if self.dead or self.signal == "stop":
            self.stopped()
        if self.signal == "interrupt":
            self.signal = None
            self.wake.clear()
            raise KeyboardInterrupt()

    def sleep(self, seconds):
        if seconds < 0:
            raise ValueError("sleep length must be non-negative")
        deadline = time.perf_counter() + seconds
        while True:
            self.check()
            remaining = deadline - time.perf_counter()
            if remaining <= 0:
                return
            self.blocked = True
            try:
                self.wake.wait(remaining)
            finally:
                self.blocked = False

    def interrupt(self):
        """Ctrl+C."""
        if self.in_user and not self.blocked:
            _async_raise(self.thread, KeyboardInterrupt)
        else:
            self.signal = "interrupt"
            self.wake.set()
            with self.emu.in_cond:
                self.emu.in_cond.notify_all()

    def kill(self):
        self.dead = True
        self.signal = "stop"
        self.wake.set()
        with self.emu.in_cond:
            self.emu.in_cond.notify_all()
        if not self.blocked:
            _async_raise(self.thread, StopRun)

    def require_boot(self, what):
        if self.phase != "boot":
            raise RuntimeError("Cannot change USB devices now (%s() only works in boot.py)" % what)

    # -- pins ---------------------------------------------------------------------
    def claim(self, pin, owner):
        if pin._number in self.claims:
            raise ValueError("%s in use" % repr(pin).replace("board.", ""))
        self.claims[pin._number] = owner

    def release(self, pin, owner):
        if self.claims.get(pin._number) is owner:
            del self.claims[pin._number]

    # -- console / files ---------------------------------------------------------
    def console_write(self, text):
        if self.phase == "boot":
            self.emu.out(text, "boot")
        elif self.emu.usb.cdc_console:
            self.emu.out(text, "console")
        else:
            self.emu.note_console_disabled()

    def resolve_path(self, path):
        text = str(path)
        rel = text.lstrip("/") if text.startswith("/") else text
        root = self.root
        resolved = (root / rel).resolve() if rel not in ("", ".") else root
        if resolved != root and root not in resolved.parents:
            raise OSError(2, "No such file/directory")
        return resolved

    def settings(self):
        path = self.root / "settings.toml"
        if self._settings is None:
            self._settings = {}
            if path.is_file():
                try:
                    data = tomllib.loads(path.read_text(encoding="utf-8"))
                    self._settings = {k: v for k, v in data.items() if isinstance(v, (str, int))}
                except (OSError, tomllib.TOMLDecodeError) as exc:
                    self.emu.out("settings.toml: %s\n" % exc, "err")
        return self._settings

    def _make_builtins(self):
        b = dict(builtins.__dict__)
        session = self

        def _print(*args, sep=" ", end="\n", file=None, flush=False):
            if file is not None and not hasattr(file, "_picoducky_console"):
                text = (" " if sep is None else sep).join(str(a) for a in args) + ("\n" if end is None else end)
                file.write(text)
                return
            text = (" " if sep is None else sep).join(str(a) for a in args) + ("\n" if end is None else end)
            session.console_write(text)

        def _input(prompt=""):
            if prompt:
                session.console_write(str(prompt))
            session.emu.awaiting_input = True
            try:
                return session.emu.read_line(session, "console")
            finally:
                session.emu.awaiting_input = False

        def _open(file, mode="r", *args, **kwargs):
            if isinstance(file, int):
                raise OSError(22, "Invalid argument")
            path = session.resolve_path(file)
            if any(c in mode for c in "wax+"):
                if not session.emu.usb.fs_writable:
                    raise OSError(30, "Read-only filesystem")
                session.emu.note_internal_write(path)
            return builtins.open(path, mode, *args, **kwargs)

        def _help(*args):
            if args:
                return builtins.help(*args)
            session.console_write(
                "Welcome to the PicoDucky emulator (CircuitPython API)!\n\n"
                "Code in code.py runs automatically; save the file to reload it.\n"
                "Press Ctrl+C to stop code and Ctrl+D to reload.\n"
                'Type "help(\'modules\')" for a list of available modules.\n')

        def _exit(code=None):
            raise SystemExit(code)

        b["__import__"] = self.importer
        b["print"] = _print
        b["input"] = _input
        b["open"] = _open
        b["help"] = _help
        b["exit"] = b["quit"] = _exit
        return b


def _async_raise(thread, exc_type):
    if thread is None or not thread.is_alive() or thread is threading.current_thread():
        return
    ctypes.pythonapi.PyThreadState_SetAsyncExc(ctypes.c_ulong(thread.ident), ctypes.py_object(exc_type))


_original_displayhook = sys.displayhook


def _displayhook(value):
    session = _ctx.bound()
    if session is None:
        return _original_displayhook(value)
    if value is not None:
        session.console_write(repr(value) + "\n")


sys.displayhook = _displayhook


# --------------------------------------------------------------------------- emulator
class Emulator:
    def __init__(self):
        self.hw = Hardware()
        self.host = VirtualHost()
        self.host.on_leds = self._host_leds
        self.project = None
        self.plugged = False
        self.mode = "off"          # off | boot | running | done | repl | bootsel | safe
        self.enumerated = False
        self.usb = UsbConfig()
        self.session = None
        self.thread = None
        self.out_q = queue.Queue()
        self.in_bufs = {"console": bytearray(), "data": bytearray()}
        self.in_cond = threading.Condition()
        self.commands = queue.Queue()
        self.next_run_mode = None
        self.next_code_file = None
        self.reset_reason = "POWER_ON"
        self.run_reason = "STARTUP"
        self.boot_time = time.monotonic()
        self.rtc_base = 946684800.0
        self.rtc_set_at = time.monotonic()
        self.autoreload = True
        self.awaiting_input = False
        self.last_error = None
        self.last_traceback = None
        self.hid_out = {}
        self.hid_in = {}
        self.files_version = 0
        self._snap = None
        self._internal_writes = set()
        self._last_scan = 0.0
        self._boot_mtime = None
        self._console_notice = False

    # ------------------------------------------------------------------ public API
    @property
    def usb_ready(self):
        return self.plugged and self.enumerated

    def open_project(self, root, code_file=None):
        """Point the emulator at a folder (and optionally a specific code file)."""
        was_plugged = self.plugged
        if was_plugged:
            self.unplug(quiet=True)
        self.project = Project(root, code_file)
        self._snap = self.project.snapshot()
        self.files_version += 1
        if was_plugged:
            self.plug()

    def plug(self):
        if self.plugged or self.project is None:
            return
        self.plugged = True
        self.out("\n[USB plugged in]\n", "sys")
        self._hard_boot("POWER_ON")

    def unplug(self, quiet=False):
        if not self.plugged:
            return
        self._kill_session()
        self.plugged = False
        self.mode = "off"
        self._set_enumerated(False)
        self.hw.reset_pins()
        if not quiet:
            self.out("\n[USB unplugged: board powered off]\n", "sys")

    def reset(self, reason="RESET_PIN"):
        """Hard reset: re-runs boot.py and re-enumerates USB."""
        if not self.plugged:
            self.plug()
            return
        self._kill_session()
        self._set_enumerated(False)
        self.out("\n[hard reset]\n", "sys")
        self._hard_boot(reason)

    def soft_reload(self, reason="AUTO_RELOAD"):
        if not self.plugged or self.mode in ("off", "bootsel"):
            return
        self._kill_session()
        messages = {
            "AUTO_RELOAD": "\nCode stopped by auto-reload. Reloading soon.\n",
            "SUPERVISOR_RELOAD": "\n",
            "REPL_RELOAD": "\n",
        }
        self.out(messages.get(reason, "\n") + "soft reboot\n\n", "sys")
        self.run_reason = reason
        if not self.enumerated:
            self._set_enumerated(True)
        self._start_worker(run_boot=False)

    def run(self):
        """'Run' button: reload code.py, or hard reset if boot.py changed."""
        self.refresh_watch()
        if not self.plugged:
            self.plug()
        elif self.mode == "bootsel" or self._boot_changed():
            self.reset("RESET_PIN")
        else:
            self.soft_reload("SUPERVISOR_RELOAD")

    def ctrl_c(self):
        s = self.session
        if s is not None and self.mode in ("running", "boot", "repl", "safe", "done"):
            s.interrupt()

    def ctrl_d(self):
        self.soft_reload("REPL_RELOAD")

    def send_input(self, channel, data):
        with self.in_cond:
            self.in_bufs[channel] += data
            self.in_cond.notify_all()

    def post(self, command, *args):
        """Ask the controlling thread to do something (used by emulated code)."""
        self.commands.put((command, args))

    def poll(self):
        """Call regularly from the controlling thread (the GUI does ~30x/s)."""
        while True:
            try:
                command, args = self.commands.get_nowait()
            except queue.Empty:
                break
            if command == "hard_reset":
                self.reset(*args)
            elif command == "soft_reload":
                self.soft_reload(*args)
        now = time.monotonic()
        if now - self._last_scan > 0.5:
            self._last_scan = now
            self._scan_files()
        self.host.tick(now)

    def drain_output(self, limit=2000):
        items = []
        try:
            while len(items) < limit:
                items.append(self.out_q.get_nowait())
        except queue.Empty:
            pass
        return items

    def out(self, text, tag="console"):
        if text:
            self.out_q.put((text, tag))

    # ------------------------------------------------------------------ USB info
    def usb_description(self):
        u = self.usb
        parts = []
        if u.cdc_console:
            parts.append("CDC serial (REPL)")
        if u.cdc_data:
            parts.append("CDC serial (data)")
        if u.msc_enabled:
            parts.append("mass storage 'CIRCUITPY'")
        if u.hid_enabled and u.hid_devices:
            names = {"keyboard": "keyboard", "mouse": "mouse", "consumer": "consumer control"}
            parts.append("HID (%s)" % ", ".join(names.get(d.kind, d.kind) for d in u.hid_devices))
        if u.midi_enabled:
            parts.append("MIDI")
        return "%s %s -- %s" % (u.manufacturer, u.product, ", ".join(parts) or "no interfaces")

    def usb_report_text(self):
        lines = []
        if not self.plugged:
            return "Not plugged in.\n\nClick 'Plug in' to power the board from USB."
        if self.mode == "bootsel":
            return ("RP2350 ROM bootloader (BOOTSEL)\n\nInterfaces:\n  mass storage 'RP2350' (drag a .uf2 here on real hardware)\n"
                    "  PICOBOOT (picotool)\n\nThe emulator runs CircuitPython code, not UF2 firmware images.\n"
                    "Release the B button (click it) and press Reset to boot normally.")
        u = self.usb
        lines.append("Device:        %s %s" % (u.manufacturer, u.product))
        if u.vid is not None or u.pid is not None:
            lines.append("VID:PID        %04X:%04X  (set in boot.py)" % (u.vid or 0, u.pid or 0))
        else:
            lines.append("VID:PID        CircuitPython default")
        lines.append("Enumerated:    %s" % ("yes" if self.enumerated else "not yet (boot.py running)"))
        lines.append("")
        lines.append("Interfaces (configured by boot.py, applied at hard reset):")
        lines.append("  [%s] CDC serial console (REPL)" % ("x" if u.cdc_console else " "))
        lines.append("  [%s] CDC serial data port" % ("x" if u.cdc_data else " "))
        lines.append("  [%s] Mass storage 'CIRCUITPY'%s" % ("x" if u.msc_enabled else " ",
                                                         "" if u.msc_enabled else "  (hidden)"))
        lines.append("  [%s] HID" % ("x" if u.hid_enabled else " "))
        lines.append("  [%s] MIDI" % ("x" if u.midi_enabled else " "))
        lines.append("")
        lines.append("CIRCUITPY writable by code: %s" % ("yes (storage.remount)" if u.fs_writable else "no (read-only)"))
        lines.append("")
        if u.hid_enabled:
            lines.append("HID devices:")
            for d in u.hid_devices:
                last_in = self.hid_in.get(id(d))
                last_out = self.hid_out.get(id(d))
                lines.append("  %-17s usage_page 0x%02X usage 0x%02X  report id %s" % (
                    repr(d), d.usage_page, d.usage, ",".join(str(r) for r in d._report_ids)))
                lines.append("      last IN  report: %s" % (last_in.hex(" ") if last_in else "-"))
                if d.kind == "keyboard":
                    leds = last_out[0] if last_out else None
                    if leds is None:
                        lines.append("      last OUT report: -")
                    else:
                        lines.append("      last OUT report: %02x  (LEDs: Num %s, Caps %s, Scroll %s)" % (
                            leds, "on" if leds & 1 else "off", "on" if leds & 2 else "off", "on" if leds & 4 else "off"))
        return "\n".join(lines)

    # ------------------------------------------------------------------ HID plumbing
    def hid_send(self, session, device, report, report_id):
        if not self.usb_ready:
            raise OSError(5, "USB not ready (the host hasn't enumerated the device)")
        if not self.usb.hid_enabled or device not in self.usb.hid_devices:
            raise OSError(19, "HID device not enabled in boot.py")
        self.hid_in[id(device)] = report
        label = device.kind if device.kind != "raw" else "HID usage_page 0x%02X usage 0x%02X" % (device.usage_page, device.usage)
        self.host.hid_report(device.kind, report, label)
        session.sleep(HID_POLL_INTERVAL)

    def hid_out_report(self, device, report_id):
        return self.hid_out.get(id(device))

    def _host_leds(self, leds):
        for d in self.usb.hid_devices:
            if d.kind == "keyboard":
                self.hid_out[id(d)] = bytes([leds])

    # ------------------------------------------------------------------ serial plumbing
    def serial_write(self, session, channel, data):
        text = data.decode("utf-8", "replace")
        if channel == "console":
            session.console_write(text)
        else:
            self.out(text, "data")

    def bytes_available(self, channel):
        with self.in_cond:
            return len(self.in_bufs[channel])

    def clear_input(self, channel):
        with self.in_cond:
            self.in_bufs[channel].clear()

    def read_bytes(self, session, channel, size, timeout):
        """Read up to `size` bytes (None = whatever arrives before the timeout)."""
        deadline = None if timeout is None else time.monotonic() + timeout
        with self.in_cond:
            while True:
                session.check()
                buf = self.in_bufs[channel]
                if size is not None and len(buf) >= size:
                    data = bytes(buf[:size])
                    del buf[:size]
                    return data
                remaining = None if deadline is None else deadline - time.monotonic()
                if remaining is not None and remaining <= 0:
                    data = bytes(buf if size is None else buf[:size])
                    del buf[: len(data)]
                    return data
                session.blocked = True
                try:
                    self.in_cond.wait(0.1 if remaining is None else min(0.1, remaining))
                finally:
                    session.blocked = False

    def read_line(self, session, channel):
        with self.in_cond:
            while True:
                session.check()
                buf = self.in_bufs[channel]
                for i, b in enumerate(buf):
                    if b in (10, 13):
                        line = bytes(buf[:i])
                        cut = i + 1
                        if b == 13 and cut < len(buf) and buf[cut] == 10:
                            cut += 1
                        del buf[:cut]
                        return line.decode("utf-8", "replace")
                session.blocked = True
                try:
                    self.in_cond.wait(0.1)
                finally:
                    session.blocked = False

    def note_console_disabled(self):
        if not self._console_notice:
            self._console_notice = True
            self.out("[emulator] print() output is hidden: boot.py disabled the USB serial console\n", "sys")

    # ------------------------------------------------------------------ files
    def note_internal_write(self, path):
        self._internal_writes.add(str(path))

    def refresh_watch(self):
        if self.project:
            self._snap = self.project.snapshot()

    def _boot_changed(self):
        bp = self.project.boot_path() if self.project else None
        mtime = bp.stat().st_mtime_ns if bp else None
        return mtime != self._boot_mtime

    def _scan_files(self):
        if self.project is None:
            return
        snap = self.project.snapshot()
        if self._snap is None:
            self._snap = snap
            return
        changed = {p for p in set(snap) | set(self._snap) if snap.get(p) != self._snap.get(p)}
        changed -= self._internal_writes
        self._internal_writes.clear()
        self._snap = snap
        if not changed:
            return
        self.files_version += 1
        if any(Path(p).name in ("boot.py", "boot.txt") for p in changed):
            self.out("\n[emulator] boot.py changed: press Reset to run it (boot.py only runs after a hard reset)\n", "sys")
        if self.autoreload and self.plugged and self.mode in ("running", "done", "boot"):
            self.soft_reload("AUTO_RELOAD")

    # ------------------------------------------------------------------ lifecycle internals
    def _set_enumerated(self, value):
        if value == self.enumerated:
            return
        self.enumerated = value
        if value:
            self.host.attach(self.usb_description())
        else:
            self.host.detach()

    def _hard_boot(self, reason):
        from .shims import microcontroller as mc
        self.reset_reason = reason
        self.run_reason = "STARTUP"
        self.boot_time = time.monotonic()
        self.rtc_base = 946684800.0
        self.rtc_set_at = time.monotonic()
        self.usb = UsbConfig()
        self.hw.reset_pins()
        self.hid_out = {}
        self.hid_in = {}
        self._console_notice = False
        with self.in_cond:
            for buf in self.in_bufs.values():
                buf.clear()
        bp = self.project.boot_path()
        self._boot_mtime = bp.stat().st_mtime_ns if bp else None
        run_mode, self.next_run_mode = self.next_run_mode, None
        if self.hw.boot_pressed or run_mode in (mc.RunMode.BOOTLOADER, mc.RunMode.UF2):
            self.mode = "bootsel"
            self.enumerated = True
            self.host.attach("RP2 Boot (RP2350 ROM bootloader) -- mass storage 'RP2350' + PICOBOOT")
            self.out("[BOOTSEL] The RP2350 started in its ROM bootloader (B button held / on_next_reset(BOOTLOADER)).\n"
                     "On real hardware an 'RP2350' drive appears for .uf2 files. Release B and press Reset to run code.\n", "sys")
            return
        self._start_worker(run_boot=True, safe=run_mode is mc.RunMode.SAFE_MODE)

    def _start_worker(self, run_boot, safe=False):
        self.hw.reset_pins()
        self.host.release_inputs()
        session = Session(self, "boot" if run_boot else "code")
        thread = threading.Thread(target=self._worker, args=(session, run_boot, safe),
                                  name="picoducky-code", daemon=True)
        session.thread = thread
        self.session = session
        self.thread = thread
        self.mode = "boot" if run_boot else "running"
        thread.start()

    def _kill_session(self):
        session, thread = self.session, self.thread
        self.session = None
        self.thread = None
        if session is None:
            return
        session.kill()
        if thread is not None and thread.is_alive() and thread is not threading.current_thread():
            for _ in range(4):
                thread.join(0.25)
                if not thread.is_alive():
                    break
                if not session.blocked:
                    _async_raise(thread, StopRun)
            if thread.is_alive() and not session.parked:
                self._force_stop(thread)
        self.hw.reset_pins()
        self.host.release_inputs()

    def _force_stop(self, thread):
        """Code that swallows StopRun (bare `except:`) gets parked by Session.stopped()."""
        thread.join(1.0)
        if thread.is_alive():
            self.out("[emulator] the previous code didn't stop (it may be stuck in a long blocking call "
                     "or a busy loop that never calls into CircuitPython); it was abandoned\n", "err")

    def _worker(self, session, run_boot, safe):
        _ctx.bind(session)
        try:
            if run_boot:
                bp = self.project.boot_path()
                if bp is not None:
                    self.out("boot.py output:\n", "sys")
                    self._run_file(session, bp)
                session.phase = "code"
                self._set_enumerated(True)
            session.phase = "code"
            if safe:
                self.mode = "safe"
                self.out("\nYou are in safe mode because:\nmicrocontroller.on_next_reset(SAFE_MODE) was called.\n"
                         "Press Reset to exit safe mode.\n", "sys")
            else:
                self.mode = "running"
                self._run_code(session)
            self._after_code(session)
        except StopRun:
            pass
        except KeyboardInterrupt:
            pass
        except BaseException as exc:  # never let the worker die silently
            self.out("[emulator] internal error: %r\n" % (exc,), "err")

    def _run_code(self, session):
        path = None
        if self.next_code_file:
            candidate = session.resolve_path(self.next_code_file)
            self.next_code_file = None
            if candidate.is_file():
                path = candidate
        if path is None:
            path = self.project.code_path()
        if self.autoreload:
            self.out("Auto-reload is on. Simply save files over USB to run them or enter REPL to disable.\n", "sys")
        else:
            self.out("Auto-reload is off.\n", "sys")
        if path is None:
            self.out("code.py output:\n", "sys")
            self.out("[emulator] no code.py, code.txt, main.py or payload.dd in %s\n" % self.project.root, "err")
            return
        self.out("%s output:\n" % path.name, "sys")
        self._run_file(session, path)

    def _after_code(self, session):
        # Like CircuitPython: when code.py ends the VM is reset, pins are released
        # and the REPL starts with a clean slate (it can't see code.py's variables).
        self.host.release_inputs()
        self.hw.reset_pins()
        session.claims.clear()
        session.pwm_slices.clear()
        session.repl_globals = None
        session.importer = Importer(session)
        session.builtins = session._make_builtins()
        self.mode = "done"
        self.out("\nCode done running.\n\nPress any key to enter the REPL. Use CTRL-D to reload.\n", "sys")
        data = self.read_bytes(session, "console", 1, None)
        if b"\x04" in data:
            self.post("soft_reload", "REPL_RELOAD")
            return
        self.clear_input("console")
        self._repl(session)

    def _run_file(self, session, path):
        try:
            source = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as exc:
            self.out("[emulator] can't read %s: %s\n" % (path, exc), "err")
            return "error"
        if self.project.is_ducky(path):
            session.in_user = True
            try:
                return ducky.run(source, session, path.name)
            except KeyboardInterrupt as exc:
                self.out(self.format_exception(exc), "err")
                return "interrupt"
            finally:
                session.in_user = False
        g = {"__name__": "__main__", "__file__": "/" + path.name, "__builtins__": session.builtins}
        session.repl_globals = g
        try:
            code = compile(source, str(path), "exec")
            session.in_user = True
            try:
                exec(code, g)
            finally:
                session.in_user = False
            self.last_error = None
            return "done"
        except StopRun:
            raise
        except SystemExit:
            return "done"
        except BaseException as exc:
            text = self.format_exception(exc)
            self.last_traceback = text
            self.last_error = text.strip().splitlines()[-1]
            self.out(text, "err")
            return "error"

    def _repl(self, session):
        self.mode = "repl"
        self.out("\nAdafruit CircuitPython 9.2.1 (PicoDucky emulator) on Raspberry Pi Pico 2 with rp2350a\n>>> ", "console")
        g = session.repl_globals or {"__name__": "__main__", "__builtins__": session.builtins}
        compiler = codeop.CommandCompiler()
        lines = []
        while True:
            try:
                line = self.read_line(session, "console")
            except KeyboardInterrupt:
                lines = []
                self.out("\nKeyboardInterrupt\n>>> ", "console")
                continue
            if "\x04" in line:
                self.post("soft_reload", "REPL_RELOAD")
                return
            lines.append(line)
            try:
                code = compiler("\n".join(lines), "<stdin>", "single")
            except (SyntaxError, ValueError, OverflowError) as exc:
                lines = []
                self.out(self.format_exception(exc), "err")
                self.out(">>> ", "console")
                continue
            if code is None:
                self.out("... ", "console")
                continue
            lines = []
            try:
                session.in_user = True
                try:
                    exec(code, g)
                finally:
                    session.in_user = False
            except StopRun:
                raise
            except SystemExit:
                pass
            except BaseException as exc:
                self.out(self.format_exception(exc), "err")
            self.out(">>> ", "console")

    # ------------------------------------------------------------------ tracebacks
    def _display_name(self, filename):
        if filename.startswith("<"):
            return filename
        try:
            rel = Path(filename).resolve().relative_to(self.project.root)
        except (ValueError, OSError):
            return None
        return rel.as_posix()

    def format_exception(self, exc):
        lines = ["Traceback (most recent call last):\n"]
        for frame in traceback.extract_tb(exc.__traceback__):
            name = self._display_name(frame.filename)
            if name is not None:
                lines.append('  File "%s", line %s, in %s\n' % (name, frame.lineno, frame.name))
        if isinstance(exc, SyntaxError) and exc.filename:
            name = self._display_name(exc.filename) or exc.filename
            lines.append('  File "%s", line %s\n' % (name, exc.lineno))
            message = exc.msg
        else:
            message = str(exc)
        lines.append("%s: %s\n" % (type(exc).__name__, message))
        return "".join(lines)
