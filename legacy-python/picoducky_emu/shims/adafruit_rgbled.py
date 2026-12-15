"""Emulated ``adafruit_rgbled`` (API-compatible with the Adafruit library)."""
from .microcontroller import Pin as _Pin
from .pwmio import PWMOut


def _map_range(x, in_min, in_max, out_min, out_max):
    mapped = (x - in_min) * (out_max - out_min) / (in_max - in_min) + out_min
    if out_min <= out_max:
        return max(min(mapped, out_max), out_min)
    return min(max(mapped, out_max), out_min)


class RGBLED:
    def __init__(self, red_pin, green_pin, blue_pin, invert_pwm=False):
        self._rgb_led_pins = [red_pin, green_pin, blue_pin]
        for i in range(len(self._rgb_led_pins)):
            if hasattr(self._rgb_led_pins[i], "duty_cycle"):
                continue
            if not isinstance(self._rgb_led_pins[i], _Pin):
                raise TypeError("RGBLED pins must be board pins or PWMOut objects")
            self._rgb_led_pins[i] = PWMOut(self._rgb_led_pins[i])
            self._rgb_led_pins[i].duty_cycle = 0
        self._invert_pwm = invert_pwm
        self._current_color = (0, 0, 0)
        self.color = self._current_color

    def __enter__(self):
        return self

    def __exit__(self, exception_type, exception_value, traceback):
        self.deinit()

    def deinit(self):
        for pin in self._rgb_led_pins:
            pin.deinit()
        self._current_color = (0, 0, 0)

    @property
    def color(self):
        return self._current_color

    @color.setter
    def color(self, value):
        if isinstance(value, int):
            try:
                # Check that integer is <= 0xffffff and create an iterable.
                if not 0 <= value <= 0xFFFFFF:
                    raise ValueError
                value = value.to_bytes(3, "big", signed=False)
            except (ValueError, OverflowError) as exc:
                raise ValueError("Only bits 0->23 valid for integer input") from exc
        elif not isinstance(value, tuple):
            raise TypeError("Color must be a tuple or 24-bit integer value.")
        if len(value) != 3:
            raise ValueError("Color must have three components")
        self._current_color = value
        for i in range(3):
            color = int(_map_range(value[i], 0, 255, 0, 65535))
            if self._invert_pwm:
                color -= 65535
                if color < 0:
                    color = -color
            self._rgb_led_pins[i].duty_cycle = abs(color)
