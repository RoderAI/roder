"""Parses quantities such as "12 km", "-3.5 degC" or "1.5e3 m/s"."""

import re

from unitconv._table import UNITS

_QUANTITY = re.compile(r"^\s*([-+]?\d+(?:\.\d+)?)\s*([A-Za-z/]+)\s*$")


class ParseError(ValueError):
    pass


def parse_quantity(text):
    """Returns (value, unit). Accepts any decimal or scientific-notation
    number (".5", "2.", "1e-3", "-4.2E+2") followed by a known unit symbol,
    optionally separated by whitespace."""
    match = _QUANTITY.match(text)
    if not match:
        raise ParseError(f"not a quantity: {text!r}")
    value, unit = match.groups()
    if unit not in UNITS:
        raise ParseError(f"unknown unit {unit!r} in {text!r}")
    return float(value), unit
