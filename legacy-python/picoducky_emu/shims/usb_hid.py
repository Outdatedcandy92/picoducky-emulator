"""CircuitPython ``usb_hid``. Reports go to the emulator's virtual host PC."""
from . import _ctx

# Standard boot-protocol style descriptors (as used by CircuitPython's defaults).
_KEYBOARD_DESCRIPTOR = bytes((
    0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, 0x01, 0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7,
    0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x81, 0x01, 0x19, 0x00,
    0x29, 0xDD, 0x15, 0x00, 0x25, 0xDD, 0x75, 0x08, 0x95, 0x06, 0x81, 0x00, 0x05, 0x08,
    0x19, 0x01, 0x29, 0x05, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x05, 0x91, 0x02,
    0x95, 0x03, 0x91, 0x01, 0xC0,
))
_MOUSE_DESCRIPTOR = bytes((
    0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x01, 0xA1, 0x00, 0x85, 0x02, 0x05, 0x09,
    0x19, 0x01, 0x29, 0x05, 0x15, 0x00, 0x25, 0x01, 0x95, 0x05, 0x75, 0x01, 0x81, 0x02,
    0x95, 0x01, 0x75, 0x03, 0x81, 0x01, 0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x81,
    0x25, 0x7F, 0x75, 0x08, 0x95, 0x02, 0x81, 0x06, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7F,
    0x75, 0x08, 0x95, 0x01, 0x81, 0x06, 0xC0, 0xC0,
))
_CONSUMER_DESCRIPTOR = bytes((
    0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x03, 0x75, 0x10, 0x95, 0x01, 0x15, 0x01,
    0x26, 0x8C, 0x02, 0x19, 0x01, 0x2A, 0x8C, 0x02, 0x81, 0x00, 0xC0,
))

_KINDS = {(0x01, 0x06): "keyboard", (0x01, 0x02): "mouse", (0x0C, 0x01): "consumer",
          (0x01, 0x05): "gamepad", (0x01, 0x04): "joystick"}


class Device:
    KEYBOARD = None
    MOUSE = None
    CONSUMER_CONTROL = None

    def __init__(self, *, report_descriptor, usage_page, usage, report_ids, in_report_lengths, out_report_lengths):
        report_ids = tuple(report_ids)
        in_report_lengths = tuple(in_report_lengths)
        out_report_lengths = tuple(out_report_lengths)
        if not (len(report_ids) == len(in_report_lengths) == len(out_report_lengths)):
            raise ValueError("report_ids, in_report_lengths and out_report_lengths must be the same length")
        if not 0 <= usage_page <= 0xFFFF or not 0 <= usage <= 0xFFFF:
            raise ValueError("usage_page and usage must be 0-65535")
        self.report_descriptor = bytes(report_descriptor)
        self._usage_page = usage_page
        self._usage = usage
        self._report_ids = report_ids
        self._in_lengths = in_report_lengths
        self._out_lengths = out_report_lengths
        self.kind = _KINDS.get((usage_page, usage), "raw")

    usage_page = property(lambda self: self._usage_page)
    usage = property(lambda self: self._usage)

    def _index(self, report_id):
        if report_id is None:
            return 0
        if report_id not in self._report_ids:
            raise ValueError("Invalid report_id")
        return self._report_ids.index(report_id)

    def send_report(self, report, report_id=None):
        session = _ctx.current()
        index = self._index(report_id)
        expected = self._in_lengths[index]
        data = bytes(report)
        if len(data) != expected:
            raise ValueError("Buffer incorrect size. Should be %d bytes." % expected)
        session.emu.hid_send(session, self, data, self._report_ids[index])

    def get_last_received_report(self, report_id=None):
        session = _ctx.current()
        index = self._index(report_id)
        return session.emu.hid_out_report(self, self._report_ids[index])

    def __repr__(self):
        names = {"keyboard": "KEYBOARD", "mouse": "MOUSE", "consumer": "CONSUMER_CONTROL"}
        if self in (Device.KEYBOARD, Device.MOUSE, Device.CONSUMER_CONTROL):
            return "<Device %s>" % names[self.kind]
        return "<Device usage_page=0x%02x usage=0x%02x>" % (self._usage_page, self._usage)


Device.KEYBOARD = Device(report_descriptor=_KEYBOARD_DESCRIPTOR, usage_page=0x01, usage=0x06,
                         report_ids=(1,), in_report_lengths=(8,), out_report_lengths=(1,))
Device.MOUSE = Device(report_descriptor=_MOUSE_DESCRIPTOR, usage_page=0x01, usage=0x02,
                      report_ids=(2,), in_report_lengths=(4,), out_report_lengths=(0,))
Device.CONSUMER_CONTROL = Device(report_descriptor=_CONSUMER_DESCRIPTOR, usage_page=0x0C, usage=0x01,
                                 report_ids=(3,), in_report_lengths=(2,), out_report_lengths=(0,))

DEFAULT_DEVICES = (Device.KEYBOARD, Device.MOUSE, Device.CONSUMER_CONTROL)


def enable(devices, boot_device=0):
    session = _ctx.current()
    session.require_boot("usb_hid.enable")
    devices = tuple(devices)
    for d in devices:
        if not isinstance(d, Device):
            raise TypeError("devices must be a sequence of usb_hid.Device")
    if boot_device not in (0, 1, 2):
        raise ValueError("boot_device must be 0, 1 or 2")
    session.emu.usb.hid_enabled = bool(devices)
    session.emu.usb.hid_devices = devices
    session.emu.usb.hid_boot_device = boot_device


def disable():
    session = _ctx.current()
    session.require_boot("usb_hid.disable")
    session.emu.usb.hid_enabled = False
    session.emu.usb.hid_devices = ()


def get_boot_device():
    return _ctx.current().emu.usb.hid_boot_device


def set_interface_name(interface_name):
    session = _ctx.current()
    session.require_boot("usb_hid.set_interface_name")
    session.emu.usb.hid_interface_name = str(interface_name)


def __getattr__(name):
    if name == "devices":
        usb = _ctx.current().emu.usb
        return usb.hid_devices if usb.hid_enabled else ()
    raise AttributeError("module 'usb_hid' has no attribute '%s'" % name)
