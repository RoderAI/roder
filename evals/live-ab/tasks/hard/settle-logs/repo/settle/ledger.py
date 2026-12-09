"""Per-shard USD running totals."""

from collections import defaultdict
from decimal import Decimal


class Ledger:
    def __init__(self):
        self.totals = defaultdict(lambda: Decimal("0.00"))
        self.counts = defaultdict(int)

    def post(self, shard, usd):
        self.totals[shard] += usd
        self.counts[shard] += 1
