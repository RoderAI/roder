"""Compact duration parsing and formatting."""

import re

from timeparse.units import UNIT_ORDER, UNIT_SECONDS

_PART = re.compile(r"(\d+)([dhms])")


def parse_duration(text):
    """Parse ``"1h30m"`` style text into whole seconds."""
    text = text.strip()
    if not text:
        raise ValueError("empty duration")
    pos = 0
    total = 0
    last_rank = -1
    for match in _PART.finditer(text):
        if match.start() != pos:
            raise ValueError(f"bad duration: {text!r}")
        rank = UNIT_ORDER.index(match.group(2))
        if rank <= last_rank:
            raise ValueError(f"units out of order: {text!r}")
        last_rank = rank
        total += int(match.group(1)) * UNIT_SECONDS[match.group(2)]
        pos = match.end()
    if pos != len(text):
        raise ValueError(f"bad duration: {text!r}")
    return total


def format_duration(seconds):
    """Format whole seconds as compact text; zero is ``"0s"``."""
    if seconds < 0:
        raise ValueError("negative duration")
    if seconds == 0:
        return "0s"
    parts = []
    for unit in UNIT_ORDER:
        size = UNIT_SECONDS[unit]
        count, seconds = divmod(seconds, size)
        if count:
            parts.append(f"{count}{unit}")
    return "".join(parts)
