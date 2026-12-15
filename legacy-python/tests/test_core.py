import threading
import time

import pytest

from helpers import editor_texts, make_emu, run_until

DOCS_KEYBOARD = '''
import time
import board
import digitalio
import usb_hid
from adafruit_hid.keyboard import Keyboard
from adafruit_hid.keyboard_layout_us import KeyboardLayoutUS
from adafruit_hid.keycode import Keycode

button = digitalio.DigitalInOut(board.GP11)
button.switch_to_input(pull=digitalio.Pull.UP)
keyboard = Keyboard(usb_hid.devices)
layout = KeyboardLayoutUS(keyboard)
print("ready")
while True:
    if not button.value:
        keyboard.send(Keycode.WINDOWS, Keycode.R)
        time.sleep(0.3)
        layout.write("notepad\\n")
        time.sleep(1)
        layout.write("Hello from PicoDucky!\\n")
        print("payload done")
        while not button.value:
            pass
    time.sleep(0.05)
'''


def press(emu, seconds=0.1):
    emu.hw.set_button(True)
    t = time.monotonic() + seconds
    while time.monotonic() < t:
        emu.poll()
        time.sleep(0.01)
    emu.hw.set_button(False)


def test_docs_keyboard_example_types_into_notepad(tmp_path):
    emu = make_emu(tmp_path, {"code.py": DOCS_KEYBOARD})
    run_until(emu, lambda o: "ready" in o)
    press(emu)
    run_until(emu, lambda o: "payload done" in o)
    run_until(emu, lambda o: True, timeout=0.2)
    texts = dict(editor_texts(emu))
    assert texts.get("Untitled - Notepad") == "Hello from PicoDucky!\n", texts
    assert not any(e["kind"] == "warn" for e in emu.host.log), [e["text"] for e in emu.host.log]
    emu.unplug()


def test_too_short_delay_loses_keystrokes_on_slow_pc(tmp_path):
    emu = make_emu(tmp_path, {"code.py": DOCS_KEYBOARD}, speed=2.5)
    run_until(emu, lambda o: "ready" in o)
    press(emu)
    run_until(emu, lambda o: "payload done" in o)
    warnings = [e["text"] for e in emu.host.log if e["kind"] == "warn"]
    assert any("LOST" in w for w in warnings), warnings
    emu.unplug()


def test_leds_active_low_and_rgbled(tmp_path):
    code = '''
import board, time
from adafruit_rgbled import RGBLED
led1 = RGBLED(board.GP12, board.GP13, board.GP14, invert_pwm=True)
led1.color = (255, 0, 0)
print("set")
while True:
    time.sleep(1)
'''
    emu = make_emu(tmp_path, {"code.py": code})
    run_until(emu, lambda o: "set" in o)
    r, g, b = emu.hw.led_rgb((12, 13, 14))
    assert r == pytest.approx(1.0) and g == 0 and b == 0
    emu.unplug()


def test_traceback_and_repl(tmp_path):
    emu = make_emu(tmp_path, {"code.py": "x = 41\nprint(undefined_name)\n"})
    out = run_until(emu, lambda o: "Press any key" in o)
    assert 'File "code.py", line 2, in <module>' in out
    assert "NameError" in out
    emu.send_input("console", b"\n")
    run_until(emu, lambda o: ">>> " in o)
    emu.send_input("console", b"x\n")
    run_until(emu, lambda o: "name 'x' is not defined" in o)  # REPL starts fresh, like CircuitPython
    emu.send_input("console", b"import board\n")
    emu.send_input("console", b"41 + 1\n")
    out = run_until(emu, lambda o: "42" in o)
    emu.unplug()


def test_pin_in_use_and_cpython_only_module(tmp_path):
    code = '''
import board, digitalio
a = digitalio.DigitalInOut(board.GP12)
try:
    b = digitalio.DigitalInOut(board.GP12)
except ValueError as e:
    print("err:", e)
try:
    import subprocess
except ImportError as e:
    print("imp:", e)
'''
    emu = make_emu(tmp_path, {"code.py": code})
    out = run_until(emu, lambda o: "imp:" in o)
    assert "err: GP12 in use" in out
    emu.unplug()


def test_stop_and_autoreload(tmp_path):
    emu = make_emu(tmp_path, {"code.py": "import time\nprint('v1')\nwhile True:\n    pass\n"})
    run_until(emu, lambda o: "v1" in o)
    time.sleep(0.05)
    (tmp_path / "code.py").write_text("print('v2')\n")
    out = run_until(emu, lambda o: "v2" in o and "Code done" in o, timeout=5)
    assert "soft reboot" in out
    emu.unplug()


def test_bare_except_loop_still_stops(tmp_path):
    code = "import time\nprint('go')\nwhile True:\n    try:\n        time.sleep(0.01)\n    except:\n        pass\n"
    emu = make_emu(tmp_path, {"code.py": code})
    run_until(emu, lambda o: "go" in o)
    t, session = emu.thread, emu.session
    emu.unplug()
    t.join(3)
    assert not t.is_alive() or session.parked  # parked threads use no CPU


def test_boot_py_disables_drive_and_sets_name(tmp_path):
    boot = "import storage, supervisor\nstorage.disable_usb_drive()\nsupervisor.set_usb_identification('Duck', 'Totally a Keyboard')\nprint('boot ran')\n"
    code = "import usb_hid\nprint(len(usb_hid.devices))\ntry:\n    usb_hid.disable()\nexcept RuntimeError as e:\n    print('rt:', e)\n"
    emu = make_emu(tmp_path, {"boot.py": boot, "code.py": code})
    out = run_until(emu, lambda o: "rt:" in o)
    assert "boot ran" in out and "\n3\n" in out
    assert "Totally a Keyboard" in emu.host.device_desc
    assert "CIRCUITPY" not in emu.host.device_desc
    emu.unplug()


def test_ducky_payload(tmp_path):
    payload = "REM test\nDELAY 100\nGUI r\nDELAY 400\nSTRING notepad\nENTER\nDELAY 1200\nSTRINGLN Quack quack\nLED_G\n"
    emu = make_emu(tmp_path, {"payload.dd": payload})
    run_until(emu, lambda o: "payload finished" in o)
    texts = dict(editor_texts(emu))
    assert texts.get("Untitled - Notepad") == "Quack quack\n", (texts, [e["text"] for e in emu.host.log])
    assert emu.hw.led_rgb((12, 13, 14)) == (0.0, 1.0, 0.0)
    emu.unplug()


def test_mouse_and_media(tmp_path):
    code = '''
import usb_hid
from adafruit_hid.mouse import Mouse
from adafruit_hid.consumer_control import ConsumerControl
from adafruit_hid.consumer_control_code import ConsumerControlCode
m = Mouse(usb_hid.devices)
m.move(x=300, y=-50)
cc = ConsumerControl(usb_hid.devices)
cc.send(ConsumerControlCode.VOLUME_INCREMENT)
print("ok")
'''
    emu = make_emu(tmp_path, {"code.py": code})
    run_until(emu, lambda o: "ok" in o)
    assert emu.host.mouse == [960 + 300, 540 - 50]
    assert emu.host.volume == 42
    emu.unplug()


def test_caps_lock_output_report(tmp_path):
    code = '''
import time, usb_hid
from adafruit_hid.keyboard import Keyboard
from adafruit_hid.keycode import Keycode
k = Keyboard(usb_hid.devices)
k.send(Keycode.CAPS_LOCK)
time.sleep(0.05)
print("caps", k.led_on(Keyboard.LED_CAPS_LOCK))
'''
    emu = make_emu(tmp_path, {"code.py": code})
    out = run_until(emu, lambda o: "caps" in o)
    assert "caps True" in out
    emu.unplug()


def test_user_lib_and_settings(tmp_path):
    files = {
        "lib/mylib/__init__.py": "from .helper import VALUE\n",
        "lib/mylib/helper.py": "import time\nVALUE = 7\n",
        "settings.toml": 'GREETING = "hi"\n',
        "code.py": "import os, mylib\nprint(mylib.VALUE, os.getenv('GREETING'))\n",
    }
    emu = make_emu(tmp_path, files)
    out = run_until(emu, lambda o: "Code done" in o)
    assert "7 hi" in out, out
    emu.unplug()


def test_input_from_serial(tmp_path):
    emu = make_emu(tmp_path, {"code.py": "name = input('Name? ')\nprint('Hi', name)\n"})
    run_until(emu, lambda o: "Name?" in o)
    emu.send_input("console", b"Duck\n")
    out = run_until(emu, lambda o: "Hi Duck" in o)
    emu.unplug()


def test_readonly_filesystem(tmp_path):
    emu = make_emu(tmp_path, {"code.py": "try:\n    open('/log.txt','w')\nexcept OSError as e:\n    print('ro', e.errno)\n"})
    out = run_until(emu, lambda o: "ro " in o)
    assert "ro 30" in out
    emu.unplug()


EXAMPLES = sorted((__import__("pathlib").Path(__file__).resolve().parents[1] / "picoducky_emu" / "examples").iterdir())


@pytest.mark.parametrize("example", EXAMPLES, ids=[p.name for p in EXAMPLES])
def test_examples_run_without_errors(tmp_path, example):
    import shutil
    dest = tmp_path / example.name
    shutil.copytree(example, dest)
    emu = make_emu(dest, {})
    end = time.monotonic() + 1.5
    out = []
    while time.monotonic() < end:
        emu.poll()
        out.extend(emu.drain_output())
        time.sleep(0.01)
    press(emu, 0.15)
    end = time.monotonic() + 1.0
    while time.monotonic() < end:
        emu.poll()
        out.extend(emu.drain_output())
        time.sleep(0.01)
    text = "".join(t for t, _ in out)
    assert "Traceback" not in text and "internal error" not in text, text
    emu.unplug()
