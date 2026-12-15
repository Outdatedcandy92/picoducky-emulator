import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from picoducky_emu.runtime import Emulator  # noqa: E402


def make_emu(tmp_path, files, speed=1.0, os_name="windows"):
    for name, text in files.items():
        p = Path(tmp_path) / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
    emu = Emulator()
    emu.host.set_os(os_name)
    emu.host.set_speed(speed)
    emu.open_project(tmp_path)
    emu.plug()
    return emu


def run_until(emu, predicate, timeout=10.0):
    out = []
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        emu.poll()
        out.extend(emu.drain_output())
        if predicate("".join(t for t, _ in out)):
            return "".join(t for t, _ in out)
        time.sleep(0.01)
    raise AssertionError("timed out; output so far:\n" + "".join(t for t, _ in out))


def editor_texts(emu):
    with emu.host.lock:
        return [(w.title, w.text) for w in emu.host.windows]
