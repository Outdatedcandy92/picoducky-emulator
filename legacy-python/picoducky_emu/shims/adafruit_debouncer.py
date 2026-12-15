"""Emulated ``adafruit_debouncer`` (Debouncer and Button)."""
from .adafruit_ticks import ticks_diff, ticks_ms

_DEBOUNCED_STATE = 0x01
_UNSTABLE_STATE = 0x02
_CHANGED_STATE = 0x04


class Debouncer:
    def __init__(self, io_or_predicate, interval=0.010):
        self._state = 0x00
        if hasattr(io_or_predicate, "value"):
            self.function = lambda: io_or_predicate.value
        else:
            self.function = io_or_predicate
        if self.function():
            self._set_state(_DEBOUNCED_STATE | _UNSTABLE_STATE)
        self._last_bounce_ticks = 0
        self._last_duration_ticks = 0
        self._state_changed_ticks = 0
        self._interval_ticks = int(interval * 1000)

    def _set_state(self, bits):
        self._state |= bits

    def _unset_state(self, bits):
        self._state &= ~bits

    def _toggle_state(self, bits):
        self._state ^= bits

    def _get_state(self, bits):
        return (self._state & bits) != 0

    def update(self, new_state=None):
        now_ticks = ticks_ms()
        self._unset_state(_CHANGED_STATE)
        current_state = self.function() if new_state is None else bool(new_state)
        if current_state != self._get_state(_UNSTABLE_STATE):
            self._last_bounce_ticks = now_ticks
            self._toggle_state(_UNSTABLE_STATE)
        elif ticks_diff(now_ticks, self._last_bounce_ticks) >= self._interval_ticks:
            if current_state != self._get_state(_DEBOUNCED_STATE):
                self._last_bounce_ticks = now_ticks
                self._toggle_state(_DEBOUNCED_STATE)
                self._set_state(_CHANGED_STATE)
                self._last_duration_ticks = ticks_diff(now_ticks, self._state_changed_ticks)
                self._state_changed_ticks = now_ticks

    @property
    def interval(self):
        return self._interval_ticks / 1000

    @interval.setter
    def interval(self, new_interval_s):
        self._interval_ticks = int(new_interval_s * 1000)

    @property
    def value(self):
        return self._get_state(_DEBOUNCED_STATE)

    @property
    def rose(self):
        return self._get_state(_DEBOUNCED_STATE) and self._get_state(_CHANGED_STATE)

    @property
    def fell(self):
        return (not self._get_state(_DEBOUNCED_STATE)) and self._get_state(_CHANGED_STATE)

    @property
    def last_duration(self):
        return self._last_duration_ticks / 1000

    @property
    def current_duration(self):
        return ticks_diff(ticks_ms(), self._state_changed_ticks) / 1000


class Button(Debouncer):
    def __init__(self, pin, short_duration_ms=200, long_duration_ms=500, value_when_pressed=False, **kwargs):
        self.short_duration_ms = short_duration_ms
        self.long_duration_ms = long_duration_ms
        self.value_when_pressed = value_when_pressed
        self.last_change_ms = ticks_ms()
        self.short_counter = 0
        self.short_to_show = 0
        self.long_registered = False
        self.long_to_show = False
        super().__init__(pin, **kwargs)

    def _pushed(self):
        return (self.value_when_pressed and self.rose) or (not self.value_when_pressed and self.fell)

    def _released(self):
        return (self.value_when_pressed and self.fell) or (not self.value_when_pressed and self.rose)

    def update(self, new_state=None):
        super().update(new_state)
        if self._pushed():
            self.last_change_ms = ticks_ms()
            self.short_counter = self.short_counter + 1
        elif self._released():
            self.last_change_ms = ticks_ms()
            if self.long_registered:
                self.long_registered = False
                self.short_counter = 0
        else:
            duration = ticks_diff(ticks_ms(), self.last_change_ms)
            if (not self.long_registered and self.value == self.value_when_pressed
                    and duration > self.long_duration_ms):
                self.long_registered = True
                self.short_to_show = 0
                self.long_to_show = True
                self.short_counter = 0
            elif duration > self.short_duration_ms:
                self.short_to_show = self.short_counter
                self.short_counter = 0

    @property
    def pressed(self):
        return self._pushed()

    @property
    def released(self):
        return self._released()

    @property
    def short_count(self):
        ret = self.short_to_show
        self.short_to_show = 0
        return ret

    @property
    def long_press(self):
        ret = self.long_to_show
        self.long_to_show = False
        return ret
