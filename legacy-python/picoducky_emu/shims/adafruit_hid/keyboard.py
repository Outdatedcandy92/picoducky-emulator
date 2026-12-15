"""``adafruit_hid.keyboard.Keyboard``: 6-key-rollover boot keyboard reports."""
from .. import _ctx
from . import find_device
from .keycode import Keycode

_MAX_KEYPRESSES = 6


class Keyboard:
    LED_NUM_LOCK = 0x01
    LED_CAPS_LOCK = 0x02
    LED_SCROLL_LOCK = 0x04
    LED_COMPOSE = 0x08

    def __init__(self, devices, timeout=None):
        self._keyboard_device = find_device(devices, usage_page=0x1, usage=0x06, timeout=timeout)
        self.report = bytearray(8)
        self.report_modifier = memoryview(self.report)[0:1]
        self.report_keys = memoryview(self.report)[2:]
        self._led_status = None
        try:
            self.release_all()
        except OSError:
            _ctx.current().sleep(1)
            self.release_all()

    def press(self, *keycodes):
        for keycode in keycodes:
            self._add_keycode_to_report(keycode)
        self._keyboard_device.send_report(self.report)

    def release(self, *keycodes):
        for keycode in keycodes:
            self._remove_keycode_from_report(keycode)
        self._keyboard_device.send_report(self.report)

    def release_all(self):
        for i in range(8):
            self.report[i] = 0
        self._keyboard_device.send_report(self.report)

    def send(self, *keycodes):
        self.press(*keycodes)
        self.release_all()

    def _add_keycode_to_report(self, keycode):
        modifier = Keycode.modifier_bit(keycode)
        if modifier:
            self.report_modifier[0] |= modifier
        else:
            report_keys = self.report_keys
            for i in range(_MAX_KEYPRESSES):
                if report_keys[i] == keycode:
                    return
            for i in range(_MAX_KEYPRESSES):
                if report_keys[i] == 0:
                    report_keys[i] = keycode
                    return
            raise ValueError("Trying to press more than six keys at once.")

    def _remove_keycode_from_report(self, keycode):
        modifier = Keycode.modifier_bit(keycode)
        if modifier:
            self.report_modifier[0] &= ~modifier
        else:
            report_keys = self.report_keys
            for i in range(_MAX_KEYPRESSES):
                if report_keys[i] == keycode:
                    report_keys[i] = 0

    @property
    def led_status(self):
        report = self._keyboard_device.get_last_received_report()
        if report is not None:
            self._led_status = report
        return self._led_status

    def led_on(self, led_code):
        status = self.led_status
        return bool(status[0] & led_code) if status else False
