"""Per-event USD conversion, rounded half-up to cents."""

from decimal import ROUND_HALF_UP, Decimal

CENT = Decimal("0.01")


def to_usd(amount, usd_per_unit):
    return (Decimal(amount) * usd_per_unit).quantize(CENT, rounding=ROUND_HALF_UP)


def signed(event):
    amount = Decimal(event["amount"])
    return -amount if event["kind"] == "refund" else amount
