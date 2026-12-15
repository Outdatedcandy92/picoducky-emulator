"""CircuitPython ``pwmio``. RP2350A: GPIO n uses PWM slice (n >> 1) & 7, channel n & 1."""
from . import _ctx
from .microcontroller import Pin as _Pin


def _check_duty(duty):
    if not isinstance(duty, int) or isinstance(duty, bool):
        raise TypeError("duty_cycle must be an int")
    if not 0 <= duty <= 65535:
        raise ValueError("duty_cycle must be 0-65535")
    return duty


class PWMOut:
    def __init__(self, pin, *, duty_cycle=0, frequency=500, variable_frequency=False):
        if not isinstance(pin, _Pin):
            raise TypeError("pin must be of type Pin, not %s" % type(pin).__name__)
        _check_duty(duty_cycle)
        if not isinstance(frequency, int) or frequency <= 0 or frequency > 75_000_000:
            raise ValueError("Invalid PWM frequency")
        session = _ctx.current()
        self._slice = (pin._number >> 1) & 7
        other = session.pwm_slices.get(self._slice)
        if other is not None and other is not self:
            if other._pin._number == pin._number:
                pass  # claim() below reports "in use"
            elif other._variable or variable_frequency or other._frequency != frequency:
                raise ValueError("Frequency must match existing PWMOut using this timer")
        session.claim(pin, self)
        self._session = session
        self._pin = pin
        self._duty = duty_cycle
        self._frequency = frequency
        self._variable = variable_frequency
        self._deinited = False
        session.pwm_slices.setdefault(self._slice, self)
        self._apply()

    def _check(self):
        _ctx.current()
        if self._deinited:
            raise ValueError("Object has been deinitialized and can no longer be used. Create a new object.")

    def _apply(self):
        self._session.hw.configure(self._pin._number, mode="pwm", duty=self._duty, frequency=self._frequency)

    def deinit(self):
        if self._deinited:
            return
        self._deinited = True
        self._session.release(self._pin, self)
        if self._session.pwm_slices.get(self._slice) is self:
            del self._session.pwm_slices[self._slice]
        self._session.hw.configure(self._pin._number, mode=None, duty=0, frequency=0)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.deinit()

    @property
    def duty_cycle(self):
        self._check()
        return self._duty

    @duty_cycle.setter
    def duty_cycle(self, value):
        self._check()
        self._duty = _check_duty(value)
        self._apply()

    @property
    def frequency(self):
        self._check()
        return self._frequency

    @frequency.setter
    def frequency(self, value):
        self._check()
        if not self._variable:
            raise AttributeError("PWM frequency not writable when variable_frequency is False on construction.")
        if not isinstance(value, int) or value <= 0:
            raise ValueError("Invalid PWM frequency")
        self._frequency = value
        self._apply()
