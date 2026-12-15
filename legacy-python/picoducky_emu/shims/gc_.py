"""CircuitPython ``gc`` (memory numbers are approximate RP2350 values)."""
import gc as _gc

collect = _gc.collect
enable = _gc.enable
disable = _gc.disable
isenabled = _gc.isenabled


def mem_free():
    return 459_000


def mem_alloc():
    return 21_000


def threshold(amount=None):
    return -1 if amount is None else None
