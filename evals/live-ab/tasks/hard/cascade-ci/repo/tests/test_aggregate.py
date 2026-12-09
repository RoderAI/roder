import datetime
import unittest
from decimal import Decimal

from ledgerkit.aggregate import monthly
from ledgerkit.parse import Txn


def t(day, amount, cat="food"):
    return Txn(datetime.date.fromisoformat(day), "x", Decimal(amount), cat)


class AggregateTest(unittest.TestCase):
    def test_years_do_not_merge(self):
        out = monthly([t("2025-12-01", "1.00"), t("2026-12-01", "2.00")])
        self.assertEqual(out, {"2025-12": {"food": Decimal("1.00")}, "2026-12": {"food": Decimal("2.00")}})


if __name__ == "__main__":
    unittest.main()
