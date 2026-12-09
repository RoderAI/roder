"""Shopping cart."""


def _fmt(cents):
    sign = "-" if cents < 0 else ""
    cents = abs(cents)
    return f"{sign}${cents // 100:,}.{cents % 100:02d}"


class Cart:
    def __init__(self):
        self.lines = []

    def add(self, name, unit_cents, qty=1):
        self.lines.append((name, unit_cents, qty))

    def total_cents(self):
        return sum(unit * qty for _, unit, qty in self.lines)

    def describe(self):
        rows = [f"{qty} x {name} @ {_fmt(unit)}" for name, unit, qty in self.lines]
        rows.append(f"total {_fmt(self.total_cents())}")
        return "\n".join(rows)
