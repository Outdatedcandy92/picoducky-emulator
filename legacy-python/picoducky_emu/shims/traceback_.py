"""CircuitPython ``traceback`` (prints to the USB serial console)."""
from . import _ctx


def format_exception(exc, value=None, tb=None, limit=None, chain=True):
    if value is not None and isinstance(value, BaseException):
        exc = value
    return [_ctx.current().emu.format_exception(exc)]


def print_exception(exc, value=None, tb=None, limit=None, file=None, chain=True):
    text = "".join(format_exception(exc, value, tb, limit, chain))
    if file is None:
        _ctx.current().console_write(text)
    else:
        file.write(text)
