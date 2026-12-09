import csv
import io
import pathlib
import unittest

from ledgerkit.aggregate import monthly
from ledgerkit.export import summary_csv
from ledgerkit.parse import read_statement

ROOT = pathlib.Path(__file__).resolve().parent.parent


class IntegrationTest(unittest.TestCase):
    def test_statement_round_trip(self):
        txns = read_statement(ROOT / "data" / "statement.csv")
        rows = list(csv.DictReader(io.StringIO(summary_csv(monthly(txns)))))
        got = {(r["month"], r["category"]): r["total"] for r in rows}
        self.assertEqual(got[("2025-12", "home")], "-212.40")
        self.assertEqual(got[("2026-12", "home")], "-1450.00")
        self.assertEqual(got[("2026-02", "gifts, misc")], "-45.00")
        self.assertEqual(got[("2026-12", "income")], "3400.00")
        self.assertEqual(len(rows), 10)


if __name__ == "__main__":
    unittest.main()
