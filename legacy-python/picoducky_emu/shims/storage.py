"""CircuitPython ``storage``. "/" is the project folder you opened (your CIRCUITPY drive)."""
from . import _ctx


class VfsFat:
    def __init__(self, block_device=None):
        pass

    @property
    def label(self):
        return "CIRCUITPY"

    @property
    def readonly(self):
        return not _ctx.current().emu.usb.fs_writable


def remount(mount_path, readonly=False, *, disable_concurrent_write_protection=False):
    session = _ctx.current()
    if mount_path != "/":
        raise OSError(22, "Invalid argument")
    usb = session.emu.usb
    if session.phase != "boot" and usb.msc_enabled and session.emu.usb_ready:
        raise RuntimeError("Cannot remount path when visible via USB.")
    usb.fs_writable = not readonly


def getmount(mount_path):
    if mount_path != "/":
        raise OSError(22, "Invalid argument")
    return VfsFat()


def disable_usb_drive():
    session = _ctx.current()
    session.require_boot("storage.disable_usb_drive")
    session.emu.usb.msc_enabled = False


def enable_usb_drive():
    session = _ctx.current()
    session.require_boot("storage.enable_usb_drive")
    session.emu.usb.msc_enabled = True


def erase_filesystem(extended=None):
    raise NotImplementedError("storage.erase_filesystem() is disabled in the emulator so it can't wipe your project folder")


def mount(filesystem, mount_path, *, readonly=False):
    raise NotImplementedError("storage.mount() isn't emulated (the PicoDucky has no SD card)")


def umount(mount):
    raise NotImplementedError("storage.umount() isn't emulated")
