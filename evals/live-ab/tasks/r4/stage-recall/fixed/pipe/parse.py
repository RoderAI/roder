"""Stage 1: parse one raw order line into a record."""

FIELDS = ("id", "ts", "customer", "sku", "qty", "price", "currency", "status")


class ParseError(ValueError):
    def __init__(self, line, reason):
        super().__init__(f"{reason}: {line!r}")
        self.line = line
        self.reason = reason


def _split(line):
    # Fields are separated by "|"; a literal "|" inside a field is written "\|".
    out, cur, i = [], [], 0
    while i < len(line):
        ch = line[i]
        if ch == "\\" and i + 1 < len(line) and line[i + 1] == "|":
            cur.append("|")
            i += 2
            continue
        if ch == "|":
            out.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
        i += 1
    out.append("".join(cur))
    return out


def _cents(text):
    text = text.strip()
    if not text or text.startswith("-"):
        raise ValueError("price")
    whole, _, frac = text.partition(".")
    if not (whole or frac) or not (whole + frac).isdigit() or len(frac) > 2:
        raise ValueError("price")
    return int(whole or "0") * 100 + int((frac + "00")[:2])


def parse_line(line):
    """Return {"id", "ts", "customer", "sku", "qty", "cents", "currency", "status"}."""
    raw = line.rstrip("\n")
    parts = _split(raw)
    if len(parts) != len(FIELDS):
        raise ParseError(raw, f"expected {len(FIELDS)} fields, got {len(parts)}")
    rec = dict(zip(FIELDS, parts))
    try:
        qty = int(rec["qty"].strip())
    except ValueError:
        raise ParseError(raw, "bad qty") from None
    if qty <= 0:
        raise ParseError(raw, "bad qty")
    try:
        cents = _cents(rec["price"])
    except ValueError:
        raise ParseError(raw, "bad price") from None
    return {
        "id": rec["id"].strip(),
        "ts": rec["ts"].strip(),
        "customer": rec["customer"],
        "sku": rec["sku"],
        "qty": qty,
        "cents": cents,
        "currency": rec["currency"],
        "status": rec["status"],
    }
