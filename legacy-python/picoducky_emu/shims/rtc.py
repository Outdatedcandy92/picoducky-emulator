"""CircuitPython ``rtc``. The board has no battery-backed clock: it starts at 2000-01-01."""
import time as _t

from . import _ctx
from . import time_ as _time


class RTC:
    @property
    def datetime(self):
        return _time.localtime()

    @datetime.setter
    def datetime(self, value):
        emu = _ctx.current().emu
        emu.rtc_base = float(_time.mktime(value))
        emu.rtc_set_at = _t.monotonic()

    @property
    def calibration(self):
        return 0

    @calibration.setter
    def calibration(self, value):
        pass


def set_time_source(rtc):
    pass
