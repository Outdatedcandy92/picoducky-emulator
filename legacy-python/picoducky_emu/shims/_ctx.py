"""Glue between the CircuitPython API shims and the running emulator session."""
import threading


class StopRun(BaseException):
    """Raised inside emulated code to stop it (reload, reset, power-off).

    It derives from BaseException so ``except Exception`` in user code
    doesn't swallow it.
    """


_tls = threading.local()


def bind(session):
    _tls.session = session


def bound():
    """The session bound to this thread, or None (never raises)."""
    return getattr(_tls, "session", None)


def current():
    """Return the session bound to this thread, raising StopRun if it was killed."""
    session = getattr(_tls, "session", None)
    if session is None:
        raise RuntimeError("CircuitPython APIs are only available inside code run by the emulator")
    if session.dead:
        session.stopped()
    return session


class Enum:
    """CircuitPython-style enum value with a readable repr."""

    __slots__ = ("_name",)

    def __init__(self, name):
        self._name = name

    def __repr__(self):
        return self._name
