"""GPIO-level model of the PicoDucky V2.x board (RP2350A).

Wiring (from the PicoDucky pinout):
  * GP11            - programmable button, switches the pin to GND (use Pull.UP)
  * GP12/GP13/GP14  - LED1 red/green/blue, common anode -> a channel lights when
                      its pin is driven LOW (that's why the docs use invert_pwm=True)
  * GP19/GP20/GP21  - LED0 red/green/blue, same wiring
  * BOOT ("B")      - BOOTSEL, only sampled by the ROM while the board powers up
"""
from __future__ import annotations

import threading
import time

NUM_PINS = 30
BUTTON_PIN = 11
LED1_PINS = (12, 13, 14)
LED0_PINS = (19, 20, 21)

PIN_FUNCTIONS = {
    11: "User button (to GND)",
    12: "LED1 red (active-low)",
    13: "LED1 green (active-low)",
    14: "LED1 blue (active-low)",
    19: "LED0 red (active-low)",
    20: "LED0 green (active-low)",
    21: "LED0 blue (active-low)",
}


class PinState:
    __slots__ = ("mode", "value", "pull", "duty", "frequency")

    def __init__(self):
        self.mode = None        # None | "in" | "out" | "od" (open drain) | "pwm"
        self.value = False      # driven level for out/od
        self.pull = None        # None | "up" | "down"
        self.duty = 0           # 0..65535 for pwm
        self.frequency = 0


class Hardware:
    """Pin states plus the two physical buttons. Thread-safe."""

    def __init__(self):
        self.lock = threading.RLock()
        self.pins = [PinState() for _ in range(NUM_PINS)]
        self.button_pressed = False
        self.boot_pressed = False
        self.nvm = bytearray(4096)
        self.version = 0
        self._listeners = []

    # -- configuration (called from emulated code) -------------------------
    def reset_pins(self):
        with self.lock:
            self.pins = [PinState() for _ in range(NUM_PINS)]
            self._listeners = []
            self.version += 1

    def configure(self, number, **fields):
        with self.lock:
            pin = self.pins[number]
            for key, value in fields.items():
                setattr(pin, key, value)
            self.version += 1

    def read(self, number):
        """Logic level seen on a pin configured as an input."""
        with self.lock:
            pin = self.pins[number]
            if pin.mode == "out":
                return pin.value
            if pin.mode == "od" and not pin.value:
                return False
            if number == BUTTON_PIN and self.button_pressed:
                return False
            if pin.pull == "down":
                return False
            # Pulled up, or floating: the LED pins float high through the LED
            # and an unpulled button pin reads high most of the time.
            return True

    # -- buttons (called from the GUI) ----------------------------------------
    def set_button(self, pressed):
        with self.lock:
            if pressed == self.button_pressed:
                return
            self.button_pressed = pressed
            self.version += 1
            listeners = list(self._listeners)
        for fn in listeners:
            try:
                fn(BUTTON_PIN)
            except Exception:  # a listener must never break the GUI
                pass

    def set_boot(self, pressed):
        with self.lock:
            self.boot_pressed = pressed
            self.version += 1

    def add_listener(self, fn):
        with self.lock:
            self._listeners.append(fn)

    def remove_listener(self, fn):
        with self.lock:
            if fn in self._listeners:
                self._listeners.remove(fn)

    # -- LED output -------------------------------------------------------------
    def channel_level(self, number, now=None):
        """Brightness 0..1 of an active-low LED channel on `number`."""
        pin = self.pins[number]
        if pin.mode in ("out", "od"):
            return 0.0 if pin.value else 1.0
        if pin.mode == "pwm":
            high = pin.duty / 65535
            if 0 < pin.frequency < 30:  # slow enough to see it blink
                phase = ((now if now is not None else time.monotonic()) * pin.frequency) % 1.0
                return 0.0 if phase < high else 1.0
            return 1.0 - high
        return 0.0

    def led_rgb(self, pins, now=None):
        with self.lock:
            return tuple(self.channel_level(n, now) for n in pins)

    def animating(self):
        with self.lock:
            return any(p.mode == "pwm" and 0 < p.frequency < 30 for p in self.pins)
