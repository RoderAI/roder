"""Shopping cart."""

from shop.money import format_money


class Cart:
    def __init__(self):
        self.lines = []

    def add(self, name, unit_cents, qty=1):
        self.lines.append((name, unit_cents, qty))

    def total_cents(self):
        return sum(unit * qty for _, unit, qty in self.lines)

    def describe(self):
        rows = [f"{qty} x {name} @ {format_money(unit)}" for name, unit, qty in self.lines]
        rows.append(f"total {format_money(self.total_cents())}")
        return "\n".join(rows)
