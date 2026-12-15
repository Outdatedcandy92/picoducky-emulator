"""CircuitPython ``supervisor``."""
import time as _t

from . import _ctx
from ._ctx import Enum as _Enum

_TICKS_PERIOD = 1 << 29


def _ticks(emu):
    return int((_t.monotonic() - emu.boot_time) * 1000) % _TICKS_PERIOD


class RunReason:
    STARTUP = _Enum("supervisor.RunReason.STARTUP")
    AUTO_RELOAD = _Enum("supervisor.RunReason.AUTO_RELOAD")
    SUPERVISOR_RELOAD = _Enum("supervisor.RunReason.SUPERVISOR_RELOAD")
    REPL_RELOAD = _Enum("supervisor.RunReason.REPL_RELOAD")


class SafeModeReason:
    NONE = _Enum("supervisor.SafeModeReason.NONE")
    PROGRAMMATIC = _Enum("supervisor.SafeModeReason.PROGRAMMATIC")


class Runtime:
    @property
    def usb_connected(self):
        return _ctx.current().emu.usb_ready

    @property
    def serial_connected(self):
        emu = _ctx.current().emu
        return emu.usb_ready and emu.usb.cdc_console

    @property
    def serial_bytes_available(self):
        return _ctx.current().emu.bytes_available("console")

    @property
    def autoreload(self):
        return _ctx.current().emu.autoreload

    @autoreload.setter
    def autoreload(self, value):
        _ctx.current().emu.autoreload = bool(value)

    @property
    def run_reason(self):
        return getattr(RunReason, _ctx.current().emu.run_reason, RunReason.STARTUP)

    @property
    def safe_mode_reason(self):
        return SafeModeReason.NONE

    @property
    def display(self):
        return None


runtime = Runtime()


def ticks_ms():
    return _ticks(_ctx.current().emu)


def reload():
    session = _ctx.current()
    session.emu.post("soft_reload", "SUPERVISOR_RELOAD")
    raise _ctx.StopRun()


def enable_autoreload():
    _ctx.current().emu.autoreload = True


def disable_autoreload():
    _ctx.current().emu.autoreload = False


def set_next_code_file(filename, *, reload_on_success=False, reload_on_error=False,
                       sticky_on_success=False, sticky_on_error=False, sticky_on_reload=False):
    emu = _ctx.current().emu
    emu.next_code_file = None if filename is None else str(filename)


def set_usb_identification(manufacturer=None, product=None, vid=-1, pid=-1):
    session = _ctx.current()
    session.require_boot("set_usb_identification")
    usb = session.emu.usb
    if manufacturer is not None:
        usb.manufacturer = str(manufacturer)
    if product is not None:
        usb.product = str(product)
    if vid != -1:
        usb.vid = int(vid)
    if pid != -1:
        usb.pid = int(pid)


def get_previous_traceback():
    return _ctx.current().emu.last_traceback


def set_rgb_status_brightness(brightness):
    pass


def reset_terminal(x_pixels, y_pixels):
    pass
