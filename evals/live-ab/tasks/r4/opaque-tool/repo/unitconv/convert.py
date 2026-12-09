"""Conversion through each dimension's base unit.

For a unit row (dimension, factor, offset): base = value * factor + offset.
"""

from unitconv._table import UNITS
from unitconv.parse import parse_quantity


class ConversionError(ValueError):
    pass


def _row(unit):
    try:
        return UNITS[unit]
    except KeyError:
        raise ConversionError(f"unknown unit {unit!r}") from None


def to_base(value, unit):
    _, factor, offset = _row(unit)
    return value * factor + offset


def from_base(base, unit):
    _, factor, offset = _row(unit)
    return base / factor - offset


def convert(value, from_unit, to_unit):
    src, dst = _row(from_unit)[0], _row(to_unit)[0]
    if src != dst:
        raise ConversionError(f"cannot convert {src} ({from_unit}) to {dst} ({to_unit})")
    return from_base(to_base(value, from_unit), to_unit)


def convert_quantity(text, to_unit):
    value, unit = parse_quantity(text)
    return convert(value, unit, to_unit)
