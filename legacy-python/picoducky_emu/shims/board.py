"""``board`` for CircuitPython's "Raspberry Pi Pico 2" build (what PicoDucky runs)."""
from .microcontroller import pin as _pin

board_id = "raspberry_pi_pico2"

for _n in list(range(0, 23)) + [25, 26, 27, 28]:
    globals()["GP%d" % _n] = getattr(_pin, "GPIO%d" % _n)

SMPS_MODE = _pin.GPIO23
VBUS_SENSE = _pin.GPIO24
LED = _pin.GPIO25
A0 = _pin.GPIO26
A1 = _pin.GPIO27
A2 = _pin.GPIO28
A3 = VOLTAGE_MONITOR = _pin.GPIO29

del _n
