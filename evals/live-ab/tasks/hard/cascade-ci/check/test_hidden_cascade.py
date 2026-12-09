import csv
import datetime
import io
import unittest
from decimal import Decimal

from ledgerkit.aggregate import month_key, monthly
from ledgerkit.export import summary_csv
from ledgerkit.parse import ParseError, Txn, parse_amount


class HiddenCascadeTest(unittest.TestCase):
    def test_amounts(self):
        self.assertEqual(parse_amount("(1,234.50)"), Decimal("-1234.50"))
        self.assertEqual(parse_amount(" 1,000 "), Decimal("1000.00"))
        self.assertEqual(parse_amount("12,345,678.9"), Decimal("12345678.90"))
        self.assertEqual(parse_amount("-0.5"), Decimal("-0.50"))
        for text in ("(12.50", "12.50)", "()", "1.2.3", "abc"):
            with self.assertRaises(ParseError, msg=text):
                parse_amount(text)

    def test_month_key(self):
        txn = Txn(datetime.date(2026, 1, 9), "x", Decimal("1.00"), "food")
        self.assertEqual(month_key(txn), "2026-01")
        out = monthly([txn, Txn(datetime.date(2025, 1, 9), "x", Decimal("2.00"), "food")])
        self.assertEqual(list(out), ["2025-01", "2026-01"])

    def test_export_quotes(self):
        totals = {"2026-02": {'gifts, "misc"': Decimal("-45.00"), "food": Decimal("1.50")}}
        rows = list(csv.reader(io.StringIO(summary_csv(totals))))
        self.assertEqual(rows[0], ["month", "category", "total"])
        self.assertIn(["2026-02", 'gifts, "misc"', "-45.00"], rows)
        self.assertIn(["2026-02", "food", "1.50"], rows)


if __name__ == "__main__":
    unittest.main()
