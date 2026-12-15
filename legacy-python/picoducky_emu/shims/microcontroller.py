"""CircuitPython ``microcontroller`` for the emulated RP2350."""
import math as _math
import time as _time

from . import _ctx
from ._ctx import Enum as _Enum

_BOARD_NAMES = set(range(0, 23)) | {25, 26, 27, 28}


class Pin:
    """An RP2350 GPIO pin."""

    __slots__ = ("_number",)

    def __init__(self, number):
        self._number = number

    def __repr__(self):
        if self._number in _BOARD_NAMES:
            return "board.GP%d" % self._number
        return "microcontroller.pin.GPIO%d" % self._number


class _PinNamespace:
    pass


pin = _PinNamespace()
for _i in range(30):
    setattr(pin, "GPIO%d" % _i, Pin(_i))
del _i


class RunMode:
    NORMAL = _Enum("microcontroller.RunMode.NORMAL")
    SAFE_MODE = _Enum("microcontroller.RunMode.SAFE_MODE")
    BOOTLOADER = _Enum("microcontroller.RunMode.BOOTLOADER")
    UF2 = _Enum("microcontroller.RunMode.UF2")


class ResetReason:
    POWER_ON = _Enum("microcontroller.ResetReason.POWER_ON")
    BROWNOUT = _Enum("microcontroller.ResetReason.BROWNOUT")
    SOFTWARE = _Enum("microcontroller.ResetReason.SOFTWARE")
    DEEP_SLEEP_ALARM = _Enum("microcontroller.ResetReason.DEEP_SLEEP_ALARM")
    RESET_PIN = _Enum("microcontroller.ResetReason.RESET_PIN")
    WATCHDOG = _Enum("microcontroller.ResetReason.WATCHDOG")
    UNKNOWN = _Enum("microcontroller.ResetReason.UNKNOWN")
    RESCUE_DEBUG = _Enum("microcontroller.ResetReason.RESCUE_DEBUG")


class Processor:
    @property
    def frequency(self):
        return 150_000_000

    @property
    def temperature(self):
        return round(27.0 + 1.5 * _math.sin(_time.monotonic() / 40.0), 2)

    @property
    def voltage(self):
        return 3.3

    @property
    def uid(self):
        return bytearray(b"\xd0\xcc\x23\x50\x5e\xed\xd0\x0c")

    @property
    def reset_reason(self):
        return getattr(ResetReason, _ctx.current().emu.reset_reason, ResetReason.UNKNOWN)


cpu = Processor()
cpus = (cpu, Processor())


class _NVM:
    """``microcontroller.nvm``: 4 KiB that survives resets (not app restarts)."""

    def __len__(self):
        return 4096

    def __getitem__(self, index):
        return _ctx.current().hw.nvm[index]

    def __setitem__(self, index, value):
        nvm = _ctx.current().hw.nvm
        if isinstance(index, slice):
            start, stop, step = index.indices(len(nvm))
            data = bytes(value)
            if len(data) != len(range(start, stop, step)):
                raise ValueError("Slice and value different lengths.")
            nvm[index] = data
        else:
            nvm[index] = value


nvm = _NVM()


def reset():
    session = _ctx.current()
    session.emu.post("hard_reset", "SOFTWARE")
    raise _ctx.StopRun()


def on_next_reset(run_mode):
    if run_mode not in (RunMode.NORMAL, RunMode.SAFE_MODE, RunMode.BOOTLOADER, RunMode.UF2):
        raise ValueError("Invalid run mode")
    _ctx.current().emu.next_run_mode = run_mode


def delay_us(delay):
    session = _ctx.current()
    if delay > 2000:
        session.sleep(delay / 1_000_000)
        return
    end = _time.perf_counter() + delay / 1_000_000
    while _time.perf_counter() < end:
        pass


def disable_interrupts():
    return 0


def enable_interrupts(state=None):
    return None
