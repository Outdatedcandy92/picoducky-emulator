"""``micropython`` helpers that CircuitPython libraries commonly import."""


def const(value):
    return value


def _passthrough(fn):
    return fn


native = viper = asm_thumb = _passthrough


def opt_level(level=None):
    return 0 if level is None else None


def mem_info(verbose=False):
    print("stack: 1024 out of 24000\nGC: total: 480000, used: 21000, free: 459000")


def qstr_info(verbose=False):
    pass


def stack_use():
    return 1024


def heap_lock():
    return 0


def heap_unlock():
    return 0


def kbd_intr(char):
    pass


def schedule(fn, arg):
    fn(arg)


def alloc_emergency_exception_buf(size):
    pass
