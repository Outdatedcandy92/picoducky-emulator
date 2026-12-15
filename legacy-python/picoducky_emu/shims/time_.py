"""CircuitPython ``time``. sleep() is interruptible so the emulator can stop code."""
import time as _t

from . import _ctx

struct_time = _t.struct_time


def sleep(seconds):
    _ctx.current().sleep(seconds)


def monotonic():
    return _t.monotonic() - _ctx.current().emu.boot_time


def monotonic_ns():
    return int(monotonic() * 1_000_000_000)


def time():
    # Like the real board: with no RTC set, the clock starts at 2000-01-01.
    emu = _ctx.current().emu
    return int(emu.rtc_base + (_t.monotonic() - emu.rtc_set_at))


def localtime(secs=None):
    if secs is None:
        secs = time()
    return _t.gmtime(secs)


def mktime(t):
    import calendar
    return int(calendar.timegm(tuple(t)))
