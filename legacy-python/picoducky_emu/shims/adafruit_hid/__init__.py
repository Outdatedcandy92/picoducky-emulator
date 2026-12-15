"""Emulated ``adafruit_hid`` (API-compatible with the Adafruit CircuitPython library)."""
import time as _time

from .. import _ctx

__version__ = "6.1.0-emulated"


def find_device(devices, *, usage_page, usage, timeout=None):
    if hasattr(devices, "send_report"):
        devices = [devices]
    device = None
    for dev in devices:
        if dev.usage_page == usage_page and dev.usage == usage and hasattr(dev, "send_report"):
            device = dev
            break
    if device is None:
        raise ValueError("Could not find matching HID device.")

    session = _ctx.current()
    if timeout is None:
        while not session.emu.usb_ready:
            session.sleep(1.0)
    else:
        start = _time.monotonic()
        while not session.emu.usb_ready and _time.monotonic() - start < timeout:
            session.sleep(0.1)
        if not session.emu.usb_ready:
            raise OSError("Failed to initialize HID device. Is USB connected?")
    return device
