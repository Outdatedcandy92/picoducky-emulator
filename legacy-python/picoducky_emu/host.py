"""A small simulated host computer that receives the PicoDucky's USB HID reports.

It decodes keyboard / mouse / consumer-control reports the same way a real OS
would (US layout), runs a tiny "window manager" that understands the common
payload shortcuts (Win+R, Cmd+Space, Ctrl+Alt+T, ...) and simulates app launch
latency, so a payload that types before Notepad has opened loses keystrokes
here just like it would on a real PC.
"""
from __future__ import annotations

import itertools
import threading
import time

SCREEN_W, SCREEN_H = 1920, 1080

OS_NAMES = {"windows": "Windows", "mac": "macOS", "linux": "Linux"}
GUI_NAMES = {"windows": "Win", "mac": "Cmd", "linux": "Super"}
SPEEDS = {"Instant": 0.0, "Fast PC": 0.5, "Realistic": 1.0, "Slow PC": 2.5}

# HID usage id -> (unshifted, shifted) on a US layout
US_CHARS = {}
for _i, _c in enumerate("abcdefghijklmnopqrstuvwxyz"):
    US_CHARS[0x04 + _i] = (_c, _c.upper())
for _i, (_a, _b) in enumerate(zip("1234567890", "!@#$%^&*()")):
    US_CHARS[0x1E + _i] = (_a, _b)
US_CHARS.update({
    0x2C: (" ", " "), 0x2D: ("-", "_"), 0x2E: ("=", "+"), 0x2F: ("[", "{"), 0x30: ("]", "}"),
    0x31: ("\\", "|"), 0x32: ("#", "~"), 0x33: (";", ":"), 0x34: ("'", '"'), 0x35: ("`", "~"),
    0x36: (",", "<"), 0x37: (".", ">"), 0x38: ("/", "?"),
})
KEYPAD_OPS = {0x54: "/", 0x55: "*", 0x56: "-", 0x57: "+"}
KEYPAD_NUM = {0x59: "1", 0x5A: "2", 0x5B: "3", 0x5C: "4", 0x5D: "5", 0x5E: "6", 0x5F: "7",
              0x60: "8", 0x61: "9", 0x62: "0", 0x63: "."}
KEY_NAMES = {
    0x28: "Enter", 0x29: "Esc", 0x2A: "Backspace", 0x2B: "Tab", 0x2C: "Space", 0x39: "CapsLock",
    0x46: "PrintScreen", 0x47: "ScrollLock", 0x48: "Pause", 0x49: "Insert", 0x4A: "Home",
    0x4B: "PageUp", 0x4C: "Delete", 0x4D: "End", 0x4E: "PageDown", 0x4F: "Right", 0x50: "Left",
    0x51: "Down", 0x52: "Up", 0x53: "NumLock", 0x58: "KeypadEnter", 0x65: "Menu", 0x66: "Power",
}
for _i in range(12):
    KEY_NAMES[0x3A + _i] = "F%d" % (_i + 1)
for _i in range(12):
    KEY_NAMES[0x68 + _i] = "F%d" % (_i + 13)

CONSUMER_NAMES = {
    0xB2: "Record", 0xB3: "Fast forward", 0xB4: "Rewind", 0xB5: "Next track", 0xB6: "Previous track",
    0xB7: "Stop", 0xB8: "Eject", 0xCD: "Play/Pause", 0xE2: "Mute", 0xE9: "Volume up",
    0xEA: "Volume down", 0x6F: "Brightness up", 0x70: "Brightness down",
}

MOD_ORDER = ("ctrl", "shift", "alt", "gui")
KC = dict(A=0x04, C=0x06, D=0x07, E=0x08, L=0x0F, N=0x11, Q=0x14, R=0x15, S=0x16, T=0x17, V=0x19,
          W=0x1A, X=0x1B, Y=0x1C, ENTER=0x28, ESC=0x29, BACKSPACE=0x2A, TAB=0x2B, SPACE=0x2C,
          F2=0x3B, F4=0x3D, DELETE=0x4C, RIGHT=0x4F, LEFT=0x50)


def key_name(kc):
    if kc in KEY_NAMES:
        return KEY_NAMES[kc]
    if kc in US_CHARS:
        c = US_CHARS[kc][0]
        return c.upper() if c.isalpha() else c
    if kc in KEYPAD_OPS:
        return "Keypad" + KEYPAD_OPS[kc]
    if kc in KEYPAD_NUM:
        return "Keypad" + KEYPAD_NUM[kc]
    return "0x%02X" % kc


def _mods(byte):
    names = set()
    if byte & 0x11:
        names.add("ctrl")
    if byte & 0x22:
        names.add("shift")
    if byte & 0x44:
        names.add("alt")
    if byte & 0x88:
        names.add("gui")
    return frozenset(names)


def _signed(b):
    return b - 256 if b > 127 else b


def _visible(text):
    return text.replace("\n", "\u23ce").replace("\t", "\u21e5").replace("\b", "\u232b")


# --------------------------------------------------------------------------- apps
# name -> (kind, title, launch latency in seconds, prompt)
APPS = {
    "windows": {
        "notepad": ("editor", "Untitled - Notepad", 0.9, ""),
        "cmd": ("terminal", "Command Prompt", 1.0, "C:\\Users\\user>"),
        "powershell": ("terminal", "Windows PowerShell", 1.8, "PS C:\\Users\\user> "),
        "pwsh": ("terminal", "PowerShell 7", 1.8, "PS C:\\Users\\user> "),
        "wt": ("terminal", "Terminal", 1.5, "PS C:\\Users\\user> "),
        "write": ("editor", "Document - WordPad", 1.2, ""),
        "wordpad": ("editor", "Document - WordPad", 1.2, ""),
        "calc": ("app", "Calculator", 1.0, ""),
        "mspaint": ("app", "Paint", 1.2, ""),
        "explorer": ("app", "File Explorer", 0.8, ""),
        "taskmgr": ("app", "Task Manager", 1.0, ""),
        "control": ("app", "Control Panel", 1.0, ""),
        "regedit": ("app", "Registry Editor", 1.0, ""),
        "chrome": ("browser", "Google Chrome", 2.0, ""),
        "msedge": ("browser", "Microsoft Edge", 2.0, ""),
        "firefox": ("browser", "Mozilla Firefox", 2.2, ""),
    },
    "mac": {
        "terminal": ("terminal", "Terminal", 1.0, "user@MacBook ~ % "),
        "textedit": ("editor", "Untitled", 1.0, ""),
        "notes": ("editor", "Notes", 1.2, ""),
        "safari": ("browser", "Safari", 1.5, ""),
        "google chrome": ("browser", "Google Chrome", 2.0, ""),
        "chrome": ("browser", "Google Chrome", 2.0, ""),
        "firefox": ("browser", "Firefox", 2.0, ""),
        "calculator": ("app", "Calculator", 0.8, ""),
        "finder": ("app", "Finder", 0.5, ""),
        "system settings": ("app", "System Settings", 1.2, ""),
    },
    "linux": {
        "terminal": ("terminal", "Terminal", 0.8, "user@ubuntu:~$ "),
        "gnome-terminal": ("terminal", "Terminal", 0.8, "user@ubuntu:~$ "),
        "xterm": ("terminal", "xterm", 0.4, "user@ubuntu:~$ "),
        "konsole": ("terminal", "Konsole", 0.8, "user@ubuntu:~$ "),
        "gedit": ("editor", "Untitled Document 1 - gedit", 0.9, ""),
        "text editor": ("editor", "Untitled Document 1 - Text Editor", 0.9, ""),
        "gnome-text-editor": ("editor", "Untitled Document 1 - Text Editor", 0.9, ""),
        "mousepad": ("editor", "Untitled 1 - Mousepad", 0.7, ""),
        "kate": ("editor", "Untitled - Kate", 1.0, ""),
        "firefox": ("browser", "Mozilla Firefox", 2.0, ""),
        "chromium": ("browser", "Chromium", 2.0, ""),
        "nautilus": ("app", "Files", 0.8, ""),
        "files": ("app", "Files", 0.8, ""),
        "gnome-calculator": ("app", "Calculator", 0.6, ""),
        "calculator": ("app", "Calculator", 0.6, ""),
    },
}


class Window:
    _ids = itertools.count(1)

    def __init__(self, kind, title, x, y, w, h, prompt=""):
        self.id = next(Window._ids)
        self.kind = kind     # editor | terminal | browser | app | run | search | message | uac
        self.title = title
        self.x, self.y, self.w, self.h = x, y, w, h
        self.text = ""
        self.input = ""
        self.prompt = prompt
        self.selected = False
        self.minimized = False
        self.choice = "no"   # uac
        self.on_yes = None   # uac
        self.hint = ""       # search: best match label


class VirtualHost:
    def __init__(self):
        self.lock = threading.RLock()
        self.version = 0
        self.os_name = "windows"
        self.speed = 1.0
        self.leds = 0x00                 # Num(1) / Caps(2) / Scroll(4) lock lights
        self.on_leds = None              # callback(leds) -> device output report
        self.connected = False
        self.device_desc = ""
        self.clipboard = ""
        self.log = []
        self.log_version = 0
        self._log_ids = itertools.count(1)
        self.t0 = time.monotonic()
        self.reset_desktop()

    # ------------------------------------------------------------------ state
    def _bump(self):
        self.version += 1

    def reset_desktop(self):
        with self.lock:
            self.windows = []
            self.focus = None
            self.pending = []
            self.mouse = [SCREEN_W / 2, SCREEN_H / 2]
            self.buttons = 0
            self.ripples = []
            self.volume = 40
            self.muted = False
            self.brightness = 70
            self.playing = False
            self.osd = None              # (label, value or None, until)
            self.locked = False
            self._prev_keys = set()
            self._prev_mods = 0
            self._gui_alone = False
            self._consumer_prev = 0
            self._bump()

    def set_os(self, os_name):
        with self.lock:
            if os_name == self.os_name:
                return
            self.os_name = os_name
            self.reset_desktop()
            self._log("info", "Host OS switched to %s (desktop reset)" % OS_NAMES[os_name])

    def set_speed(self, speed):
        with self.lock:
            self.speed = speed

    # ------------------------------------------------------------------ logging
    def _log(self, kind, text, merge=None, data=None):
        now = time.monotonic()
        entry = {"id": next(self._log_ids), "t": now - self.t0, "t2": now, "kind": kind,
                 "text": text, "merge": merge, "data": data}
        self.log.append(entry)
        if len(self.log) > 1500:
            del self.log[:500]
        self.log_version += 1
        return entry

    def _last_mergeable(self, merge):
        if self.log and merge is not None:
            last = self.log[-1]
            if last["merge"] == merge and time.monotonic() - last["t2"] < 2.0:
                return last
        return None

    def _log_typed(self, window, chars):
        merge = ("type", window.id)
        last = self._last_mergeable(merge)
        if last:
            last["data"] += chars
            last["t2"] = time.monotonic()
        else:
            last = self._log("type", "", merge, chars)
        last["text"] = 'typed into "%s": %s' % (window.title, _visible(last["data"]))
        self.log_version += 1

    def _log_lost(self, chars, why):
        merge = ("lost", why)
        last = self._last_mergeable(merge)
        if last:
            last["data"] += chars
            last["t2"] = time.monotonic()
        else:
            last = self._log("warn", "", merge, chars)
        hint = ""
        if self.pending:
            hint = " -- '%s' was still opening, add a longer delay" % self.pending[0]["title"]
        last["text"] = "LOST %d keystroke(s) (%s): %s%s" % (len(last["data"]), why, _visible(last["data"]), hint)
        self.log_version += 1

    def _log_mouse_move(self, dx, dy):
        merge = ("move",)
        last = self._last_mergeable(merge)
        if last:
            last["data"][0] += dx
            last["data"][1] += dy
            last["t2"] = time.monotonic()
        else:
            last = self._log("mouse", "", merge, [dx, dy])
        last["text"] = "mouse moved by (%+d, %+d) -> now at (%d, %d)" % (
            last["data"][0], last["data"][1], self.mouse[0], self.mouse[1])
        self.log_version += 1

    def clear_log(self):
        with self.lock:
            self.log.clear()
            self.t0 = time.monotonic()
            self.log_version += 1

    # ------------------------------------------------------------------ USB
    def attach(self, desc):
        with self.lock:
            self.connected = True
            self.device_desc = desc
            self._prev_keys = set()
            self._prev_mods = 0
            self._log("usb", "USB device connected: %s" % desc)
            self._bump()
        if self.on_leds:
            self.on_leds(self.leds)

    def detach(self):
        with self.lock:
            if not self.connected:
                return
            if self._prev_keys or self._prev_mods:
                self._log("warn", "device disconnected while keys were held down")
            self.connected = False
            self._prev_keys = set()
            self._prev_mods = 0
            self.buttons = 0
            self._log("usb", "USB device disconnected")
            self._bump()

    def release_inputs(self):
        """The device stopped (reload/reset): forget held keys and buttons."""
        with self.lock:
            self._prev_keys = set()
            self._prev_mods = 0
            self.buttons = 0
            self._consumer_prev = 0
            self._bump()

    def toggle_led(self, bit):
        with self.lock:
            self._set_leds(self.leds ^ bit)
            self._bump()

    def _set_leds(self, value):
        self.leds = value
        if self.on_leds:
            self.on_leds(value)

    # ------------------------------------------------------------------ reports
    def hid_report(self, kind, report, label=""):
        with self.lock:
            self._process_due(time.monotonic())
            if kind == "keyboard" and len(report) == 8:
                self._keyboard(report)
            elif kind == "mouse" and len(report) >= 3:
                self._mouse(report)
            elif kind == "consumer" and len(report) >= 2:
                self._consumer(report)
            else:
                merge = ("raw", label)
                last = self._last_mergeable(merge)
                if last:
                    last["data"] += 1
                    last["t2"] = time.monotonic()
                    last["text"] = "%s report x%d (latest: %s)" % (label or kind, last["data"], report.hex(" "))
                    self.log_version += 1
                else:
                    self._log("raw", "%s report: %s" % (label or kind, report.hex(" ")), merge, 1)
            self._bump()

    # keyboard ---------------------------------------------------------------
    def _keyboard(self, report):
        modbyte = report[0]
        keys = [k for k in report[2:8] if k]
        if keys and all(k == 0x01 for k in keys):
            self._log("warn", "keyboard reported rollover error (too many keys)")
            return
        mods = _mods(modbyte)
        prev_mods = _mods(self._prev_mods)
        new_keys = [k for k in keys if k not in self._prev_keys]
        if "gui" in mods and "gui" not in prev_mods:
            self._gui_alone = not keys
        if new_keys or (mods - prev_mods - {"gui"}):
            self._gui_alone = False
        for k in new_keys:
            self._key_down(k, mods)
        if "gui" in prev_mods and "gui" not in mods and self._gui_alone and not keys:
            self._gui_alone = False
            self._gui_tap()
        self._prev_keys = set(keys)
        self._prev_mods = modbyte

    def _combo_label(self, mods, kc):
        names = {"ctrl": "Ctrl", "shift": "Shift", "alt": "Alt" if self.os_name != "mac" else "Option",
                 "gui": GUI_NAMES[self.os_name]}
        return "+".join([names[m] for m in MOD_ORDER if m in mods] + [key_name(kc)])

    def _key_down(self, kc, mods):
        label = self._combo_label(mods, kc)
        if self.locked:
            self._log_lost(key_name(kc) if len(key_name(kc)) == 1 else "[%s]" % label, "screen is locked")
            return
        if mods & {"ctrl", "alt", "gui"}:
            if not self._shortcut(mods, kc, label):
                self._log("key", label)
            return
        shift = "shift" in mods
        if kc == 0x39:
            self._set_leds(self.leds ^ 0x02)
            self._log("key", "CapsLock -> %s" % ("ON" if self.leds & 0x02 else "off"))
            return
        if kc == 0x53:
            self._set_leds(self.leds ^ 0x01)
            self._log("key", "NumLock -> %s" % ("ON" if self.leds & 0x01 else "off"))
            return
        if kc == 0x47:
            self._set_leds(self.leds ^ 0x04)
            self._log("key", "ScrollLock -> %s" % ("ON" if self.leds & 0x04 else "off"))
            return
        ch = None
        if kc in US_CHARS:
            base, shifted = US_CHARS[kc]
            if base.isalpha():
                ch = shifted if shift ^ bool(self.leds & 0x02) else base
            else:
                ch = shifted if shift else base
        elif kc in KEYPAD_OPS:
            ch = KEYPAD_OPS[kc]
        elif kc in KEYPAD_NUM and self.leds & 0x01:
            ch = KEYPAD_NUM[kc]
        if ch is not None:
            self._type(ch)
        elif kc in (0x28, 0x58):
            self._enter()
        elif kc == 0x2A:
            self._backspace()
        elif kc == 0x2B:
            self._type("\t")
        elif kc == 0x29:
            self._escape(label)
        elif kc == 0x4C:
            self._delete(label)
        elif kc in (0x4F, 0x50) and self.focus is not None and self.focus.kind == "uac":
            self.focus.choice = "yes" if kc == 0x50 else "no"
            self._log("key", "%s (UAC: '%s' selected)" % (label, self.focus.choice.title()))
        else:
            self._log("key", label)

    def _target(self):
        w = self.focus
        if w is None or w.minimized:
            return None
        return w

    def _type(self, ch):
        w = self._target()
        if w is None:
            self._log_lost(ch, "no window has focus")
            return
        if w.kind in ("app", "message", "uac"):
            self._log_lost(ch, "'%s' doesn't take text input" % w.title)
            return
        if w.selected:
            if w.kind == "editor":
                w.text = ""
            else:
                w.input = ""
            w.selected = False
        if w.kind == "editor":
            w.text += ch
        else:
            w.input += ch
            if w.kind == "search":
                w.hint = self._search_hint(w.input)
        self._warn_if_pending(w)
        self._log_typed(w, ch)

    def _warn_if_pending(self, w):
        for p in self.pending:
            if not p.get("warned"):
                p["warned"] = True
                self._log("warn", "keystrokes went to '%s' while '%s' was still opening -- add a delay"
                          % (w.title, p["title"]))

    def _enter(self):
        w = self._target()
        if w is None:
            self._log_lost("\n", "no window has focus")
            return
        if w.kind in ("app",):
            self._log("key", "Enter (in %s)" % w.title)
            return
        self._log_typed(w, "\n")
        if w.kind in ("run", "search"):
            cmd = w.input.strip()
            self._close(w)
            if cmd:
                self._launch(cmd, w.kind)
        elif w.kind == "editor":
            if w.selected:
                w.text, w.selected = "", False
            w.text += "\n"
        elif w.kind == "terminal":
            line = w.input
            w.text += w.prompt + line + "\n"
            w.input = ""
            self._terminal_exec(w, line)
        elif w.kind == "browser":
            url = w.input.strip()
            if url:
                w.text = "Loaded %s\n\n(the virtual PC has no network: nothing was downloaded)" % url
                self._log("cmd", "browser navigated to %s" % url)
        elif w.kind == "message":
            self._close(w)
        elif w.kind == "uac":
            self._uac_answer(w, w.choice == "yes")

    def _backspace(self):
        w = self._target()
        if w is None:
            self._log_lost("\b", "no window has focus")
            return
        if w.kind in ("app", "message", "uac"):
            return
        if w.selected:
            if w.kind == "editor":
                w.text = ""
            else:
                w.input = ""
            w.selected = False
        elif w.kind == "editor":
            w.text = w.text[:-1]
        else:
            w.input = w.input[:-1]
        self._log_typed(w, "\b")

    def _escape(self, label):
        w = self._target()
        self._log("key", label)
        if w is not None and w.kind in ("run", "search", "message"):
            self._close(w)
        elif w is not None and w.kind == "uac":
            self._uac_answer(w, False)

    def _delete(self, label):
        w = self._target()
        self._log("key", label)
        if w is not None and w.selected:
            if w.kind == "editor":
                w.text = ""
            else:
                w.input = ""
            w.selected = False

    # shortcuts ------------------------------------------------------------------
    def _shortcut(self, mods, kc, label):
        o = self.os_name
        edit = "gui" if o == "mac" else "ctrl"

        def combo(*names, key):
            return mods == frozenset(names) and kc == key

        w = self._target()

        if o == "windows":
            if combo("gui", key=KC["R"]):
                self._log("key", label + "  (open Run dialog)")
                self._open_later("Run", 0.25, lambda: self._new_window("run", "Run"))
                return True
            if combo("gui", key=KC["S"]):
                self._log("key", label + "  (open Search)")
                self._open_later("Search", 0.35, lambda: self._new_window("search", "Search"))
                return True
            if combo("gui", key=KC["E"]):
                self._log("key", label + "  (File Explorer)")
                self._launch("explorer", "shortcut")
                return True
            if combo("gui", key=KC["D"]):
                self._log("key", label + "  (show desktop)")
                for win in self.windows:
                    win.minimized = True
                self.focus = None
                return True
            if combo("gui", key=KC["L"]) or combo("ctrl", "alt", key=KC["DELETE"]):
                self._lock(label)
                return True
            if combo("ctrl", "shift", key=KC["ESC"]):
                self._log("key", label + "  (Task Manager)")
                self._launch("taskmgr", "shortcut")
                return True
            if combo("alt", key=KC["Y"]) and w is not None and w.kind == "uac":
                self._log("key", label)
                self._uac_answer(w, True)
                return True
            if combo("alt", key=KC["N"]) and w is not None and w.kind == "uac":
                self._log("key", label)
                self._uac_answer(w, False)
                return True
            if combo("ctrl", "shift", key=KC["ENTER"]) and w is not None and w.kind in ("run", "search"):
                self._log("key", label + "  (run as administrator)")
                cmd = w.input.strip()
                self._close(w)
                if cmd:
                    self._launch(cmd, w.kind, admin=True)
                return True
        elif o == "mac":
            if combo("gui", key=KC["SPACE"]):
                self._log("key", label + "  (Spotlight)")
                self._open_later("Spotlight", 0.3, lambda: self._new_window("search", "Spotlight"))
                return True
            if combo("ctrl", "gui", key=KC["Q"]):
                self._lock(label)
                return True
            if combo("gui", key=KC["Q"]) or combo("gui", key=KC["W"]):
                self._log("key", label + ("  (close '%s')" % w.title if w else ""))
                if w is not None:
                    self._close(w)
                return True
            if combo("gui", key=KC["TAB"]):
                self._log("key", label + "  (switch app)")
                self._cycle()
                return True
            if combo("gui", key=KC["N"]) and w is not None and w.kind in ("editor", "terminal"):
                self._log("key", label + "  (new window)")
                self._new_window(w.kind, w.title, w.prompt)
                return True
        else:  # linux
            if combo("ctrl", "alt", key=KC["T"]):
                self._log("key", label + "  (open Terminal)")
                self._launch("terminal", "shortcut")
                return True
            if combo("alt", key=KC["F2"]):
                self._log("key", label + "  (Run a command)")
                self._open_later("Run a Command", 0.3, lambda: self._new_window("run", "Run a Command"))
                return True
            if combo("gui", key=KC["L"]) or combo("ctrl", "alt", key=KC["L"]):
                self._lock(label)
                return True

        if o != "mac":
            if combo("alt", key=KC["F4"]):
                self._log("key", label + ("  (close '%s')" % w.title if w else ""))
                if w is not None:
                    self._close(w)
                return True
            if combo("alt", key=KC["TAB"]):
                self._log("key", label + "  (switch window)")
                self._cycle()
                return True

        # editing shortcuts
        term_shift = w is not None and w.kind == "terminal" and o == "linux"
        copy_mods = ("ctrl", "shift") if term_shift else (edit,)
        if combo(edit, key=KC["A"]):
            self._log("key", label + "  (select all)")
            if w is not None:
                w.selected = True
            return True
        if combo(*copy_mods, key=KC["C"]) or combo(edit, key=KC["X"]):
            if w is not None and w.selected:
                self.clipboard = w.text if w.kind == "editor" else w.input
                if kc == KC["X"]:
                    if w.kind == "editor":
                        w.text = ""
                    else:
                        w.input = ""
                    w.selected = False
                self._log("key", label + "  (copied %d chars)" % len(self.clipboard))
            elif w is not None and w.kind == "terminal" and kc == KC["C"] and not term_shift:
                w.text += w.prompt + w.input + "^C\n"
                w.input = ""
                self._log("key", label + "  (interrupt)")
            else:
                self._log("key", label + "  (nothing selected)")
            return True
        if combo(*copy_mods, key=KC["V"]):
            self._log("key", label + "  (paste %d chars)" % len(self.clipboard))
            for ch in self.clipboard:
                self._type(ch)
            return True
        if combo(edit, key=KC["S"]):
            self._log("key", label + ("  (save '%s')" % w.title if w else ""))
            return True
        if combo(edit, key=KC["L"]) and w is not None and w.kind == "browser":
            self._log("key", label + "  (focus address bar)")
            w.selected = True
            return True
        if combo(edit, key=KC["W"]) and w is not None and w.kind == "browser":
            self._log("key", label + "  (close tab)")
            self._close(w)
            return True
        return False

    def _gui_tap(self):
        if self.locked:
            return
        if self.os_name == "windows":
            self._log("key", "Win  (Start menu)")
            self._open_later("Start", 0.35, lambda: self._new_window("search", "Start"))
        elif self.os_name == "linux":
            self._log("key", "Super  (Activities)")
            self._open_later("Activities", 0.35, lambda: self._new_window("search", "Activities"))
        else:
            self._log("key", "Cmd")

    def _lock(self, label):
        self._log("key", label + "  (lock screen)")
        self.locked = True

    def unlock(self):
        with self.lock:
            if self.locked:
                self.locked = False
                self._log("info", "screen unlocked (by you)")
                self._bump()

    # windows ---------------------------------------------------------------------
    def _new_window(self, kind, title, prompt=""):
        n = len([w for w in self.windows if w.kind not in ("run", "search", "message", "uac")])
        if kind == "run":
            if self.os_name == "windows":
                geo = (16, SCREEN_H - 90 - 16 - 380, 820, 380)
            else:
                geo = (SCREEN_W / 2 - 330, 300, 660, 120)
        elif kind == "search":
            if self.os_name == "windows":
                geo = (SCREEN_W / 2 - 360, SCREEN_H - 48 - 12 - 660, 720, 660)
            elif self.os_name == "mac":
                geo = (SCREEN_W / 2 - 400, 250, 800, 120)
            else:
                geo = (SCREEN_W / 2 - 360, 110, 720, 150)
        elif kind == "message":
            geo = (SCREEN_W / 2 - 450, SCREEN_H / 2 - 180, 900, 340)
        elif kind == "uac":
            geo = (SCREEN_W / 2 - 450, SCREEN_H / 2 - 300, 900, 600)
        else:
            sizes = {"editor": (1080, 680), "terminal": (1000, 600), "browser": (1300, 760), "app": (760, 500)}
            ww, hh = sizes.get(kind, (900, 600))
            top = 60 if self.os_name != "windows" else 40
            geo = (120 + (n % 6) * 60, top + (n % 6) * 50, ww, hh)
        w = Window(kind, title, *geo, prompt=prompt)
        if kind == "terminal":
            banners = {
                "Command Prompt": "Microsoft Windows [Version 10.0.22631]\n(c) Microsoft Corporation. All rights reserved.\n\n",
                "Windows PowerShell": "Windows PowerShell\nCopyright (C) Microsoft Corporation. All rights reserved.\n\n",
            }
            w.text = banners.get(title.replace("Administrator: ", ""), "")
        self.windows.append(w)
        self.focus = w
        if kind not in ("run", "search"):
            self._log("info", "'%s' opened and has focus" % title)
        return w

    def _close(self, w):
        if w in self.windows:
            self.windows.remove(w)
        if self.focus is w:
            visible = [x for x in self.windows if not x.minimized]
            self.focus = visible[-1] if visible else None

    def _cycle(self):
        visible = [x for x in self.windows if x.kind not in ("run", "search")]
        if len(visible) < 2:
            return
        top = visible[-1]
        nxt = visible[-2]
        self.windows.remove(nxt)
        self.windows.append(nxt)
        nxt.minimized = False
        self.focus = nxt
        _ = top

    def focus_at(self, x, y):
        """Hit test: focus the topmost window under (x, y) (screen coordinates)."""
        for w in reversed(self.windows):
            if not w.minimized and w.x <= x <= w.x + w.w and w.y <= y <= w.y + w.h:
                self.windows.remove(w)
                self.windows.append(w)
                self.focus = w
                return w
        self.focus = None
        return None

    def user_click(self, x, y):
        """You clicked the virtual screen in the GUI."""
        with self.lock:
            if self.locked:
                self.locked = False
                self._log("info", "screen unlocked (by you)")
            else:
                w = self.focus_at(x, y)
                self._log("info", "you focused %s" % ("'%s'" % w.title if w else "the desktop"))
            self._bump()

    # launching ------------------------------------------------------------------
    def _open_later(self, title, base_latency, factory):
        delay = base_latency * self.speed
        self.pending.append({"due": time.monotonic() + delay, "title": title, "fn": factory})
        if delay <= 0:
            self._process_due(time.monotonic())

    def _process_due(self, now):
        if not self.pending:
            return False
        due = [p for p in self.pending if p["due"] <= now]
        if not due:
            return False
        for p in sorted(due, key=lambda p: p["due"]):
            self.pending.remove(p)
            p["fn"]()
        return True

    def _resolve(self, cmd):
        low = cmd.strip().lower()
        if low.endswith(".exe"):
            low = low[:-4]
        first = low.split()[0] if low else ""
        apps = APPS[self.os_name]
        if low.startswith(("http://", "https://", "www.")):
            kind, title, lat, prompt = {"windows": APPS["windows"]["msedge"], "mac": APPS["mac"]["safari"],
                                        "linux": APPS["linux"]["firefox"]}[self.os_name]
            return kind, title, lat, prompt, cmd.strip()
        for key in (low, first):
            if key in apps:
                kind, title, lat, prompt = apps[key]
                arg = cmd.strip()[len(key):].strip()
                return kind, title, lat, prompt, arg
        return None

    def _search_hint(self, text):
        low = text.strip().lower()
        if not low:
            return ""
        apps = APPS[self.os_name]
        for name, (kind, title, lat, prompt) in apps.items():
            if name.startswith(low) or title.lower().startswith(low):
                return title
        return ""

    def _launch(self, cmd, source, admin=False):
        resolved = self._resolve(cmd)
        if resolved is None and source == "search":
            hint = self._search_hint(cmd)
            if hint:
                for name, (kind, title, lat, prompt) in APPS[self.os_name].items():
                    if title == hint:
                        resolved = (kind, title, lat, prompt, "")
                        break
        if resolved is None:
            if self.os_name == "windows" and source == "run":
                self._log("warn", "Windows cannot find '%s'" % cmd)
                self._open_later("error", 0.2, lambda: self._message(
                    "Run", "Windows cannot find '%s'. Make sure you typed the name correctly, and then try again." % cmd))
            elif source == "terminal":
                return False
            else:
                self._log("warn", "no app matches '%s' -- nothing opened" % cmd)
            return False
        kind, title, lat, prompt, arg = resolved
        self._log("cmd", "launch: %s%s" % (cmd, "  (as administrator)" if admin else ""))

        def create():
            t = ("Administrator: " + title) if admin and kind == "terminal" else title
            w = self._new_window(kind, t, prompt.replace("C:\\Users\\user", "C:\\Windows\\system32") if admin else prompt)
            if kind == "browser" and arg:
                w.input = arg
                w.text = "Loaded %s\n\n(the virtual PC has no network: nothing was downloaded)" % arg
            return w

        if admin and self.os_name == "windows":
            def ask():
                u = self._new_window("uac", "User Account Control")
                u.text = title
                u.on_yes = lambda: self._open_later(title, lat, create)
            self._open_later("User Account Control", 0.8, ask)
        else:
            self._open_later(title, lat, create)
        return True

    def _uac_answer(self, w, yes):
        self._close(w)
        if yes:
            self._log("cmd", "UAC prompt approved (Yes)")
            if w.on_yes:
                w.on_yes()
        else:
            self._log("warn", "UAC prompt answered No -- the program did not start")

    def _message(self, title, text):
        w = self._new_window("message", title)
        w.text = text

    def _terminal_exec(self, w, line):
        cmd = line.strip()
        if not cmd:
            return
        self._log("cmd", "%s ran: %s" % (w.title, cmd))
        low = cmd.lower()
        if low in ("cls", "clear"):
            w.text = ""
            return
        if low == "exit":
            self._close(w)
            return
        if low.startswith("echo "):
            w.text += cmd[5:].strip().strip('"').strip("'") + "\n"
            return
        for prefix in ("start ", "open -a ", "open ", "xdg-open "):
            if low.startswith(prefix):
                if self._launch(cmd[len(prefix):].strip().strip('"'), "terminal"):
                    return
        if self._resolve(cmd) is not None and self._launch(cmd, "terminal"):
            return
        w.text += "[virtual PC] command recorded, not executed\n"

    # mouse ---------------------------------------------------------------------------
    def _mouse(self, report):
        buttons = report[0]
        dx = _signed(report[1])
        dy = _signed(report[2])
        wheel = _signed(report[3]) if len(report) > 3 else 0
        if dx or dy:
            self.mouse[0] = min(SCREEN_W - 1, max(0, self.mouse[0] + dx))
            self.mouse[1] = min(SCREEN_H - 1, max(0, self.mouse[1] + dy))
            self._log_mouse_move(dx, dy)
        pressed = buttons & ~self.buttons
        for bit, name in ((1, "left"), (2, "right"), (4, "middle"), (8, "back"), (16, "forward")):
            if pressed & bit:
                self._click(name)
        self.buttons = buttons
        if wheel:
            self._log("mouse", "scroll %s by %d" % ("up" if wheel > 0 else "down", abs(wheel)))

    def _click(self, name):
        x, y = self.mouse
        self.ripples.append((x, y, time.monotonic()))
        if self.locked:
            self._log("mouse", "%s click on the lock screen" % name)
            return
        if name == "left":
            w = self.focus_at(x, y)
            self._log("mouse", "left click at (%d, %d) on %s" % (x, y, "'%s'" % w.title if w else "the desktop"))
        else:
            self._log("mouse", "%s click at (%d, %d)" % (name, x, y))

    # consumer control ----------------------------------------------------------------
    def _consumer(self, report):
        code = report[0] | (report[1] << 8)
        if code == 0:
            self._consumer_prev = 0
            return
        if code == self._consumer_prev:
            return
        self._consumer_prev = code
        name = CONSUMER_NAMES.get(code, "consumer code 0x%03X" % code)
        until = time.monotonic() + 1.5
        if code == 0xE9:
            self.volume = min(100, self.volume + 2)
            self.muted = False
            self.osd = ("Volume", self.volume, until)
        elif code == 0xEA:
            self.volume = max(0, self.volume - 2)
            self.osd = ("Volume", self.volume, until)
        elif code == 0xE2:
            self.muted = not self.muted
            self.osd = ("Muted" if self.muted else "Unmuted", None if self.muted else self.volume, until)
        elif code == 0xCD:
            self.playing = not self.playing
            self.osd = ("Playing" if self.playing else "Paused", None, until)
        elif code in (0x6F, 0x70):
            self.brightness = max(0, min(100, self.brightness + (10 if code == 0x6F else -10)))
            self.osd = ("Brightness", self.brightness, until)
        else:
            self.osd = (name, None, until)
        self._log("media", name + ("  (volume %d%%)" % self.volume if code in (0xE9, 0xEA) else ""))

    # ----------------------------------------------------------------------- periodic
    def tick(self, now=None):
        now = time.monotonic() if now is None else now
        with self.lock:
            changed = self._process_due(now)
            if self.osd and now > self.osd[2]:
                self.osd = None
                changed = True
            if self.ripples:
                keep = [r for r in self.ripples if now - r[2] < 0.6]
                changed = changed or len(keep) != len(self.ripples) or True
                self.ripples = keep
            if changed:
                self._bump()
