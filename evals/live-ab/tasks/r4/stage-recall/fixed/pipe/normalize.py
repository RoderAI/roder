"""Stage 2: normalize a parsed record (UTC epoch seconds, canonical fields)."""

import calendar

STATUS = {
    "paid": "paid",
    "shipped": "shipped",
    "refunded": "refunded",
    "refund": "refunded",
    "cancelled": "cancelled",
    "canceled": "cancelled",
    "pending": "pending",
}


def _offset_seconds(text):
    """Seconds east of UTC for "Z", "+HH:MM", "-HH:MM", "+HHMM" or "-HHMM"."""
    if text in ("Z", "z", ""):
        return 0
    sign, body = text[0], text[1:].replace(":", "")
    if sign not in "+-" or len(body) != 4 or not body.isdigit():
        raise ValueError(f"bad utc offset {text!r}")
    hours, minutes = int(body[:2]), int(body[2:])
    if sign == "-":
        return -(hours * 3600 + minutes * 60)
    return hours * 3600 + minutes * 60


def to_epoch(ts):
    """"2026-03-01T12:30:00+02:00" -> seconds since the epoch, UTC."""
    date, _, rest = ts.partition("T")
    clock, offset = rest[:8], rest[8:]
    year, month, day = (int(x) for x in date.split("-"))
    hour, minute, second = (int(x) for x in clock.split(":"))
    local = calendar.timegm((year, month, day, hour, minute, second, 0, 0, 0))
    return local - _offset_seconds(offset)


def normalize(rec):
    out = dict(rec)
    out["ts"] = to_epoch(rec["ts"])
    out["customer"] = rec["customer"].strip().lower()
    out["sku"] = rec["sku"].strip()
    out["currency"] = rec["currency"].strip().upper()
    out["status"] = STATUS.get(rec["status"].strip().lower(), "unknown")
    return out
