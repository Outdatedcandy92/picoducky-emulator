"""``adafruit_hid.consumer_control.ConsumerControl``: media/volume keys."""
import struct as _struct

from .. import _ctx
from . import find_device


class ConsumerControl:
    def __init__(self, devices, timeout=None):
        self._consumer_device = find_device(devices, usage_page=0x0C, usage=0x01, timeout=timeout)
        self._report = bytearray(2)
        try:
            self.release()
        except OSError:
            _ctx.current().sleep(1)
            self.release()

    def send(self, consumer_code):
        self.press(consumer_code)
        self.release()

    def press(self, consumer_code):
        _struct.pack_into("<H", self._report, 0, consumer_code)
        self._consumer_device.send_report(self._report)

    def release(self):
        self._report[0] = self._report[1] = 0x0
        self._consumer_device.send_report(self._report)
