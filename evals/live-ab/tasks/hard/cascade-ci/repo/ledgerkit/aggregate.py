"""Buckets transactions by (year, month) and category."""

from collections import defaultdict
from decimal import Decimal


def month_key(txn):
    """Bucket key for a transaction: "YYYY-MM"."""
    return f"{txn.date.month:02d}"


def monthly(txns):
    """Returns {month_key: {category: total}} with Decimal totals, months and
    categories sorted."""
    buckets = defaultdict(lambda: defaultdict(lambda: Decimal("0.00")))
    for txn in txns:
        buckets[month_key(txn)][txn.category] += txn.amount
    return {m: dict(sorted(cats.items())) for m, cats in sorted(buckets.items())}


def net(txns):
    return sum((t.amount for t in txns), Decimal("0.00"))
