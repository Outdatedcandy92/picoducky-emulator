"""CircuitPython ``usb_midi`` (enable/disable only; MIDI traffic isn't emulated)."""
from . import _ctx


def enable():
    session = _ctx.current()
    session.require_boot("usb_midi.enable")
    session.emu.usb.midi_enabled = True


def disable():
    session = _ctx.current()
    session.require_boot("usb_midi.disable")
    session.emu.usb.midi_enabled = False


def __getattr__(name):
    if name == "ports":
        return ()
    raise AttributeError("module 'usb_midi' has no attribute '%s'" % name)
