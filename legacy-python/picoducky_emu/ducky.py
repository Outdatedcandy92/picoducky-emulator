"""DuckyScript 1.0 interpreter (plus a few DuckyScript 3.0 commands).

Runs ``payload.dd``-style files through the same emulated ``adafruit_hid``
keyboard that CircuitPython code uses, so the host PC sees identical reports.
"""
from __future__ import annotations

from .hardware import BUTTON_PIN, LED1_PINS
from .shims import _ctx
from .shims.adafruit_hid.keyboard import Keyboard
from .shims.adafruit_hid.keyboard_layout_us import KeyboardLayoutUS
from .shims.adafruit_hid.keycode import Keycode
from .shims import digitalio, usb_hid
from .shims.microcontroller import pin as _pin

KEYS = {
    "ENTER": Keycode.ENTER, "RETURN": Keycode.ENTER, "ESC": Keycode.ESCAPE, "ESCAPE": Keycode.ESCAPE,
    "BACKSPACE": Keycode.BACKSPACE, "TAB": Keycode.TAB, "SPACE": Keycode.SPACE,
    "CAPSLOCK": Keycode.CAPS_LOCK, "DELETE": Keycode.DELETE, "DEL": Keycode.DELETE,
    "INSERT": Keycode.INSERT, "HOME": Keycode.HOME, "END": Keycode.END,
    "PAGEUP": Keycode.PAGE_UP, "PAGEDOWN": Keycode.PAGE_DOWN,
    "UP": Keycode.UP_ARROW, "UPARROW": Keycode.UP_ARROW, "DOWN": Keycode.DOWN_ARROW,
    "DOWNARROW": Keycode.DOWN_ARROW, "LEFT": Keycode.LEFT_ARROW, "LEFTARROW": Keycode.LEFT_ARROW,
    "RIGHT": Keycode.RIGHT_ARROW, "RIGHTARROW": Keycode.RIGHT_ARROW,
    "PRINTSCREEN": Keycode.PRINT_SCREEN, "SCROLLLOCK": Keycode.SCROLL_LOCK, "NUMLOCK": Keycode.KEYPAD_NUMLOCK,
    "PAUSE": Keycode.PAUSE, "BREAK": Keycode.PAUSE, "MENU": Keycode.APPLICATION, "APP": Keycode.APPLICATION,
    "CTRL": Keycode.LEFT_CONTROL, "CONTROL": Keycode.LEFT_CONTROL, "SHIFT": Keycode.LEFT_SHIFT,
    "ALT": Keycode.LEFT_ALT, "OPTION": Keycode.LEFT_ALT, "GUI": Keycode.GUI, "WINDOWS": Keycode.GUI,
    "COMMAND": Keycode.GUI, "SUPER": Keycode.GUI,
}
for _i in range(1, 13):
    KEYS["F%d" % _i] = getattr(Keycode, "F%d" % _i)

UNSUPPORTED = {"VAR", "IF", "ELSE", "END_IF", "WHILE", "END_WHILE", "FUNCTION", "END_FUNCTION",
               "DEFINE", "RETURN_FN", "BUTTON_DEF", "END_BUTTON", "RANDOM_CHAR", "RANDOM_LETTER"}
DUCKY_WORDS = {"REM", "DELAY", "STRING", "STRINGLN", "DEFAULT_DELAY", "DEFAULTDELAY", "GUI", "WINDOWS",
               "CTRL", "CONTROL", "ALT", "SHIFT", "ENTER", "COMMAND", "REPEAT", "ATTACKMODE", "LED_R",
               "LED_G", "LED_OFF", "WAIT_FOR_BUTTON_PRESS", "REM_BLOCK", "HOLD", "RELEASE", "PRINT"}


def looks_like_ducky(text):
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        return line.split()[0].upper() in DUCKY_WORDS
    return False


class DuckyError(Exception):
    pass


def run(source, session, filename):
    out = session.emu.out
    kbd = Keyboard(usb_hid.DEFAULT_DEVICES if not session.emu.usb.hid_enabled else session.emu.usb.hid_devices)
    layout = KeyboardLayoutUS(kbd)
    state = {"default_delay": 0, "leds": None, "button": None}
    lines = source.splitlines()

    def keycodes(tokens, n):
        codes = []
        for tok in tokens:
            up = tok.upper()
            if up in KEYS:
                codes.append(KEYS[up])
            elif len(tok) == 1:
                ch = tok.lower() if tok.isalpha() else tok
                codes.extend(layout.keycodes(ch))
            else:
                raise DuckyError("line %d: unknown key or command '%s'" % (n, tok))
        return codes

    def leds(r, g):
        if state["leds"] is None:
            state["leds"] = []
            for num in LED1_PINS:
                io = digitalio.DigitalInOut(getattr(_pin, "GPIO%d" % num))
                io.switch_to_output(value=True)  # active-low: True = off
                state["leds"].append(io)
        red, green, blue = state["leds"]
        red.value, green.value, blue.value = (not r), (not g), True

    def wait_button():
        if state["button"] is None:
            b = digitalio.DigitalInOut(getattr(_pin, "GPIO%d" % BUTTON_PIN))
            b.switch_to_input(pull=digitalio.Pull.UP)
            state["button"] = b
        out("%s: waiting for button press (GP11)...\n" % filename, "ducky")
        while state["button"].value:
            session.sleep(0.01)
        while not state["button"].value:
            session.sleep(0.01)

    def execute(n, line):
        cmd, _, arg = line.partition(" ")
        up = cmd.upper()
        if up == "STRING":
            layout.write(arg)
        elif up == "STRINGLN":
            layout.write(arg + "\n")
        elif up == "DELAY":
            session.sleep(_number(arg, n) / 1000)
        elif up in ("DEFAULT_DELAY", "DEFAULTDELAY"):
            state["default_delay"] = _number(arg, n)
        elif up == "PRINT":
            session.console_write(arg + "\n")
        elif up == "LED_R":
            leds(True, False)
        elif up == "LED_G":
            leds(False, True)
        elif up == "LED_OFF":
            leds(False, False)
        elif up == "WAIT_FOR_BUTTON_PRESS":
            wait_button()
        elif up == "HOLD":
            kbd.press(*keycodes(arg.split(), n))
        elif up == "RELEASE":
            if arg.strip():
                kbd.release(*keycodes(arg.split(), n))
            else:
                kbd.release_all()
        elif up in ("ATTACKMODE", "SAVE_HOST_KEYBOARD_LOCK_STATE", "RESTORE_HOST_KEYBOARD_LOCK_STATE"):
            out("%s:%d: %s ignored by the emulator\n" % (filename, n, up), "ducky")
        elif up in UNSUPPORTED or up.startswith("$"):
            raise DuckyError("line %d: '%s' (DuckyScript 3.0 logic) isn't supported by the emulator" % (n, cmd))
        else:
            tokens = []
            for tok in line.split():
                if "-" in tok and len(tok) > 1 and all(p.upper() in KEYS or len(p) == 1 for p in tok.split("-") if p):
                    tokens.extend(p for p in tok.split("-") if p)
                else:
                    tokens.append(tok)
            kbd.press(*keycodes(tokens, n))
            kbd.release_all()

    prev = None
    i = 0
    try:
        while i < len(lines):
            n = i + 1
            raw = lines[i]
            line = raw.strip()
            i += 1
            if not line:
                continue
            word = line.split()[0].upper()
            if word == "REM":
                continue
            if word == "REM_BLOCK":
                while i < len(lines) and lines[i].strip().upper() != "END_REM":
                    i += 1
                i += 1
                continue
            if line.upper() in ("STRING", "STRINGLN"):
                end = "END_" + line.upper()
                block = []
                while i < len(lines) and lines[i].strip().upper() != end:
                    block.append(lines[i].strip())
                    i += 1
                if i >= len(lines):
                    raise DuckyError("line %d: %s block is missing %s" % (n, line.upper(), end))
                i += 1
                text = "".join(block) if line.upper() == "STRING" else "".join(b + "\n" for b in block)
                out("%s:%d: %s block (%d lines)\n" % (filename, n, line.upper(), len(block)), "ducky")
                layout.write(text)
                prev = None
                continue
            if word == "REPEAT":
                if prev is None:
                    raise DuckyError("line %d: REPEAT has nothing to repeat" % n)
                count = _number(line[6:].strip(), n)
                out("%s:%d: REPEAT %d\n" % (filename, n, count), "ducky")
                for _ in range(count):
                    execute(*prev)
                    if state["default_delay"]:
                        session.sleep(state["default_delay"] / 1000)
                continue
            out("%s:%d: %s\n" % (filename, n, line if len(line) < 70 else line[:67] + "..."), "ducky")
            execute(n, line)
            prev = (n, line)
            if state["default_delay"]:
                session.sleep(state["default_delay"] / 1000)
    except DuckyError as exc:
        kbd.release_all()
        out("%s, %s\n" % (filename, exc), "err")
        return "error"
    except ValueError as exc:
        kbd.release_all()
        out("%s, line %d: %s\n" % (filename, i, exc), "err")
        return "error"
    kbd.release_all()
    # Like pico-ducky: stay running after the payload so LED state stays visible.
    out("%s: payload finished (board idles; save or press Run to replay)\n" % filename, "sys")
    while True:
        session.sleep(3600)


def _number(text, n):
    try:
        return int(text.strip())
    except ValueError:
        raise DuckyError("line %d: expected a number, got '%s'" % (n, text.strip())) from None
