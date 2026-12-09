"""Collector registry.

New API (1.0)::

    @collector("http.latency", unit=Unit.MILLISECONDS, help="p50 request latency")
    def http_latency():
        ...

Deprecated pre-1.0 API, kept until every collector is migrated::

    register("http.latency", http_latency, "ms", help="p50 request latency")
"""

import enum
import warnings
from dataclasses import dataclass


class Unit(enum.Enum):
    SECONDS = "s"
    MILLISECONDS = "ms"
    MICROSECONDS = "us"
    BYTES = "By"
    BYTES_PER_SECOND = "By/s"
    COUNT = "1"
    PERCENT = "%"
    CELSIUS = "Cel"


@dataclass(frozen=True)
class Collector:
    name: str
    fn: object
    unit: Unit
    help: str

    def read(self):
        return self.fn()


_COLLECTORS = {}


def _add(name, fn, unit, help):
    if not isinstance(unit, Unit):
        raise TypeError(f"collector {name!r}: unit must be a Unit, got {unit!r}")
    if name in _COLLECTORS:
        raise ValueError(f"duplicate collector {name!r}")
    _COLLECTORS[name] = Collector(name, fn, unit, help)
    return fn


def collector(name, *, unit, help=""):
    """Decorator: registers the decorated zero-argument function."""

    def wrap(fn):
        return _add(name, fn, unit, help)

    return wrap


# Free-form unit strings accepted by the deprecated API.
_LEGACY_UNITS = {
    None: Unit.COUNT,
    "": Unit.COUNT,
    "count": Unit.COUNT,
    "n": Unit.COUNT,
    "s": Unit.SECONDS,
    "sec": Unit.SECONDS,
    "secs": Unit.SECONDS,
    "ms": Unit.MILLISECONDS,
    "millis": Unit.MILLISECONDS,
    "us": Unit.MICROSECONDS,
    "bytes": Unit.BYTES,
    "B": Unit.BYTES,
    "bps": Unit.BYTES_PER_SECOND,
    "bytes/s": Unit.BYTES_PER_SECOND,
    "pct": Unit.PERCENT,
    "%": Unit.PERCENT,
    "percent": Unit.PERCENT,
    "C": Unit.CELSIUS,
    "celsius": Unit.CELSIUS,
}


def register(name, fn, unit=None, help=""):
    """Deprecated: use the @collector decorator with a Unit member."""
    warnings.warn("registry.register is deprecated; use @collector", DeprecationWarning, stacklevel=2)
    try:
        resolved = _LEGACY_UNITS[unit]
    except KeyError:
        raise ValueError(f"collector {name!r}: unknown legacy unit {unit!r}") from None
    return _add(name, fn, resolved, help)


def all_collectors():
    return dict(sorted(_COLLECTORS.items()))


def snapshot():
    """{name: {"unit": unit value, "help": help, "value": current reading}}."""
    return {
        name: {"unit": c.unit.value, "help": c.help, "value": c.read()}
        for name, c in all_collectors().items()
    }
