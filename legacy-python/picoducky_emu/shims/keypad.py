"""CircuitPython ``keypad`` (``Keys`` only; the PicoDucky has one button)."""
import collections as _collections
import threading as _threading

from . import _ctx
from . import supervisor as _supervisor
from .microcontroller import Pin as _Pin


class Event:
    def __init__(self, key_number=0, pressed=True, timestamp=None):
        self._key_number = key_number
        self._pressed = pressed
        self._timestamp = timestamp

    key_number = property(lambda self: self._key_number)
    pressed = property(lambda self: self._pressed)
    released = property(lambda self: not self._pressed)
    timestamp = property(lambda self: self._timestamp)

    def __eq__(self, other):
        return isinstance(other, Event) and other._key_number == self._key_number and other._pressed == self._pressed

    def __hash__(self):
        return hash((self._key_number, self._pressed))

    def __repr__(self):
        return "<Event: key_number %d %s>" % (self._key_number, "pressed" if self._pressed else "released")


class EventQueue:
    def __init__(self, max_events):
        self._events = _collections.deque()
        self._max = max_events
        self._lock = _threading.Lock()
        self.overflowed = False

    def _put(self, event):
        with self._lock:
            if len(self._events) >= self._max:
                self.overflowed = True
                return
            self._events.append(event)

    def get(self):
        _ctx.current()
        with self._lock:
            return self._events.popleft() if self._events else None

    def get_into(self, event):
        _ctx.current()
        with self._lock:
            if not self._events:
                return False
            e = self._events.popleft()
        event._key_number, event._pressed, event._timestamp = e._key_number, e._pressed, e._timestamp
        return True

    def clear(self):
        with self._lock:
            self._events.clear()
            self.overflowed = False

    def __len__(self):
        return len(self._events)

    def __bool__(self):
        return bool(self._events)


class Keys:
    def __init__(self, pins, *, value_when_pressed, pull=True, interval=0.020, max_events=64, debounce_threshold=1):
        session = _ctx.current()
        pins = tuple(pins)
        for p in pins:
            if not isinstance(p, _Pin):
                raise TypeError("pin must be of type Pin, not %s" % type(p).__name__)
        for p in pins:
            session.claim(p, self)
        self._session = session
        self._pins = pins
        self._vwp = bool(value_when_pressed)
        pull_dir = ("down" if self._vwp else "up") if pull else None
        for p in pins:
            session.hw.configure(p._number, mode="in", pull=pull_dir, value=False)
        self._events = EventQueue(max_events)
        self._state = [self._is_pressed(i) for i in range(len(pins))]
        self._deinited = False
        session.hw.add_listener(self._on_change)

    def _is_pressed(self, i):
        return self._session.hw.read(self._pins[i]._number) == self._vwp

    def _on_change(self, number):
        for i, p in enumerate(self._pins):
            if p._number == number:
                now = self._is_pressed(i)
                if now != self._state[i]:
                    self._state[i] = now
                    self._events._put(Event(i, now, _supervisor._ticks(self._session.emu)))

    @property
    def events(self):
        return self._events

    @property
    def key_count(self):
        return len(self._pins)

    def reset(self):
        self._events.clear()
        for i in range(len(self._pins)):
            self._state[i] = self._is_pressed(i)
            if self._state[i]:
                self._events._put(Event(i, True, _supervisor._ticks(self._session.emu)))

    def deinit(self):
        if self._deinited:
            return
        self._deinited = True
        self._session.hw.remove_listener(self._on_change)
        for p in self._pins:
            self._session.release(p, self)
            self._session.hw.configure(p._number, mode=None, pull=None)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.deinit()


class KeyMatrix:
    def __init__(self, *args, **kwargs):
        raise NotImplementedError("keypad.KeyMatrix isn't emulated: the PicoDucky has no key matrix")


class ShiftRegisterKeys:
    def __init__(self, *args, **kwargs):
        raise NotImplementedError("keypad.ShiftRegisterKeys isn't emulated on the PicoDucky")
