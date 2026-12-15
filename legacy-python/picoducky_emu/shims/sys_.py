"""CircuitPython-flavoured ``sys``: stdout/stdin are the USB serial console."""
import sys as _sys
import types as _types

from . import _ctx


class _Stdout:
    def write(self, text):
        if isinstance(text, (bytes, bytearray)):
            text = bytes(text).decode("utf-8", "replace")
        _ctx.current().console_write(text)
        return len(text)

    def flush(self):
        pass


class _Stdin:
    def read(self, n=1):
        session = _ctx.current()
        return session.emu.read_bytes(session, "console", n, None).decode("utf-8", "replace")

    def readline(self):
        session = _ctx.current()
        return session.emu.read_line(session, "console") + "\n"


stdout = stderr = _Stdout()
stdin = _Stdin()
argv = []
byteorder = "little"
maxsize = 2147483647
platform = "RP2350"
version = "3.4.0; CircuitPython 9.2.1 on PicoDucky emulator"
version_info = (3, 4, 0)
implementation = _types.SimpleNamespace(name="circuitpython", version=(9, 2, 1), _machine="Raspberry Pi Pico 2 with rp2350a", _mpy=0)
path = ["", "/", ".frozen", "/lib"]


def exit(retval=0):
    raise SystemExit(retval)


def print_exception(exc, file=None):
    text = _ctx.current().emu.format_exception(exc)
    if file is None:
        stdout.write(text)
    else:
        file.write(text)


def __getattr__(name):
    if name == "modules":
        return _ctx.current().importer.modules
    raise AttributeError("module 'sys' has no attribute '%s'" % name)
