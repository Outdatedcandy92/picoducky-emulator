"""CircuitPython ``usb_cdc``. ``console`` is the Serial tab; ``data`` is the data-port terminal."""
import time as _t

from . import _ctx


class Serial:
    def __init__(self, channel):
        self._channel = channel
        self._timeout = 1.0
        self._write_timeout = None

    def __repr__(self):
        return "<Serial %s>" % self._channel

    @property
    def connected(self):
        return _ctx.current().emu.usb_ready

    @property
    def in_waiting(self):
        return _ctx.current().emu.bytes_available(self._channel)

    @property
    def out_waiting(self):
        return 0

    @property
    def timeout(self):
        return self._timeout

    @timeout.setter
    def timeout(self, value):
        self._timeout = value

    @property
    def write_timeout(self):
        return self._write_timeout

    @write_timeout.setter
    def write_timeout(self, value):
        self._write_timeout = value

    def read(self, size=-1):
        session = _ctx.current()
        want = None if size is None or size < 0 else size
        return session.emu.read_bytes(session, self._channel, want, self._timeout)

    def readinto(self, buf):
        data = self.read(len(buf))
        buf[: len(data)] = data
        return len(data)

    def readline(self, size=-1):
        session = _ctx.current()
        deadline = None if self._timeout is None else _t.monotonic() + self._timeout
        out = bytearray()
        while size < 0 or len(out) < size:
            remaining = None if deadline is None else max(0.0, deadline - _t.monotonic())
            chunk = session.emu.read_bytes(session, self._channel, 1, remaining)
            if not chunk:
                break
            out += chunk
            if chunk == b"\n":
                break
        return bytes(out)

    def readlines(self):
        lines = []
        while True:
            line = self.readline()
            if not line:
                return lines
            lines.append(line)

    def write(self, buf):
        session = _ctx.current()
        data = buf.encode() if isinstance(buf, str) else bytes(buf)
        session.emu.serial_write(session, self._channel, data)
        return len(data)

    def flush(self):
        pass

    def reset_input_buffer(self):
        _ctx.current().emu.clear_input(self._channel)

    def reset_output_buffer(self):
        pass


_console = Serial("console")
_data = Serial("data")


def enable(*, console=True, data=False):
    session = _ctx.current()
    session.require_boot("usb_cdc.enable")
    session.emu.usb.cdc_console = bool(console)
    session.emu.usb.cdc_data = bool(data)


def disable():
    enable(console=False, data=False)


def __getattr__(name):
    if name == "console":
        return _console if _ctx.current().emu.usb.cdc_console else None
    if name == "data":
        return _data if _ctx.current().emu.usb.cdc_data else None
    raise AttributeError("module 'usb_cdc' has no attribute '%s'" % name)
