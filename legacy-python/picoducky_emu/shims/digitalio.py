"""CircuitPython ``digitalio``."""
from . import _ctx
from ._ctx import Enum as _Enum
from .microcontroller import Pin as _Pin


class Direction:
    INPUT = _Enum("digitalio.Direction.INPUT")
    OUTPUT = _Enum("digitalio.Direction.OUTPUT")


class Pull:
    UP = _Enum("digitalio.Pull.UP")
    DOWN = _Enum("digitalio.Pull.DOWN")


class DriveMode:
    PUSH_PULL = _Enum("digitalio.DriveMode.PUSH_PULL")
    OPEN_DRAIN = _Enum("digitalio.DriveMode.OPEN_DRAIN")


def _pull_name(pull):
    if pull is None:
        return None
    if pull is Pull.UP:
        return "up"
    if pull is Pull.DOWN:
        return "down"
    raise ValueError("Invalid pull value.")


class DigitalInOut:
    def __init__(self, pin):
        if not isinstance(pin, _Pin):
            raise TypeError("pin must be of type Pin, not %s" % type(pin).__name__)
        session = _ctx.current()
        session.claim(pin, self)
        self._session = session
        self._pin = pin
        self._direction = Direction.INPUT
        self._pull = None
        self._drive_mode = DriveMode.PUSH_PULL
        self._value = False
        self._deinited = False
        self._apply()

    # -- helpers --------------------------------------------------------------
    def _check(self):
        _ctx.current()
        if self._deinited:
            raise ValueError("Object has been deinitialized and can no longer be used. Create a new object.")

    def _apply(self):
        if self._direction is Direction.INPUT:
            self._session.hw.configure(self._pin._number, mode="in", pull=_pull_name(self._pull), value=False)
        else:
            mode = "od" if self._drive_mode is DriveMode.OPEN_DRAIN else "out"
            self._session.hw.configure(self._pin._number, mode=mode, pull=None, value=self._value)

    # -- API ------------------------------------------------------------------
    def deinit(self):
        if self._deinited:
            return
        self._deinited = True
        self._session.release(self._pin, self)
        self._session.hw.configure(self._pin._number, mode=None, pull=None, value=False)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.deinit()

    def switch_to_output(self, value=False, drive_mode=DriveMode.PUSH_PULL):
        self._check()
        if drive_mode not in (DriveMode.PUSH_PULL, DriveMode.OPEN_DRAIN):
            raise ValueError("Invalid drive mode.")
        self._direction = Direction.OUTPUT
        self._drive_mode = drive_mode
        self._value = bool(value)
        self._apply()

    def switch_to_input(self, pull=None):
        self._check()
        _pull_name(pull)
        self._direction = Direction.INPUT
        self._pull = pull
        self._apply()

    @property
    def direction(self):
        self._check()
        return self._direction

    @direction.setter
    def direction(self, value):
        if value is Direction.INPUT:
            self.switch_to_input()
        elif value is Direction.OUTPUT:
            self.switch_to_output()
        else:
            raise ValueError("Invalid direction.")

    @property
    def value(self):
        self._check()
        if self._direction is Direction.OUTPUT and self._drive_mode is DriveMode.PUSH_PULL:
            return self._value
        return self._session.hw.read(self._pin._number)

    @value.setter
    def value(self, value):
        self._check()
        if self._direction is Direction.INPUT:
            raise AttributeError("Cannot set value when direction is input.")
        self._value = bool(value)
        self._apply()

    @property
    def pull(self):
        self._check()
        if self._direction is Direction.OUTPUT:
            raise AttributeError("Pull not used when direction is output.")
        return self._pull

    @pull.setter
    def pull(self, value):
        self._check()
        if self._direction is Direction.OUTPUT:
            raise AttributeError("Pull not used when direction is output.")
        _pull_name(value)
        self._pull = value
        self._apply()

    @property
    def drive_mode(self):
        self._check()
        if self._direction is Direction.INPUT:
            raise AttributeError("Drive mode not used when direction is input.")
        return self._drive_mode

    @drive_mode.setter
    def drive_mode(self, value):
        self._check()
        if self._direction is Direction.INPUT:
            raise AttributeError("Drive mode not used when direction is input.")
        if value not in (DriveMode.PUSH_PULL, DriveMode.OPEN_DRAIN):
            raise ValueError("Invalid drive mode.")
        self._drive_mode = value
        self._apply()
