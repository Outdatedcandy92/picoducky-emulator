"""CircuitPython ``os``, rooted at the project folder (your CIRCUITPY drive)."""
import collections as _collections
import os as _os

from . import _ctx

sep = "/"

_uname = _collections.namedtuple("uname_result", "sysname nodename release version machine")


def _path(path):
    return _ctx.current().resolve_path(path)


def _writable(path):
    session = _ctx.current()
    if not session.emu.usb.fs_writable:
        raise OSError(30, "Read-only filesystem")
    resolved = session.resolve_path(path)
    session.emu.note_internal_write(resolved)
    return resolved


def listdir(path="."):
    return _os.listdir(_path(path))


def ilistdir(path="."):
    p = _path(path)
    for name in _os.listdir(p):
        full = _os.path.join(p, name)
        yield (name, 0x4000 if _os.path.isdir(full) else 0x8000, 0, 0 if _os.path.isdir(full) else _os.path.getsize(full))


def stat(path):
    st = _os.stat(_path(path))
    mode = 0x4000 if _os.path.isdir(_path(path)) else 0x8000
    return (mode, 0, 0, 0, 0, 0, st.st_size, int(st.st_atime), int(st.st_mtime), int(st.st_ctime))


def statvfs(path):
    return (1024, 1024, 1984, 1200, 1200, 0, 0, 0, 0, 255)


def getcwd():
    return "/"


def chdir(path):
    if _path(path) != _path("/"):
        raise OSError(1, "Changing directory isn't emulated; use absolute paths like /lib/file.txt")


def mkdir(path):
    _os.mkdir(_writable(path))


def rmdir(path):
    _os.rmdir(_writable(path))


def remove(path):
    _os.remove(_writable(path))


unlink = remove


def rename(old, new):
    _os.rename(_writable(old), _writable(new))


def sync():
    pass


def urandom(n):
    return _os.urandom(n)


def uname():
    return _uname("rp2350", "rp2350", "9.2.1", "9.2.1 (PicoDucky emulator)", "Raspberry Pi Pico 2 with rp2350a")


def getenv(key, default=None):
    return _ctx.current().settings().get(key, default)
