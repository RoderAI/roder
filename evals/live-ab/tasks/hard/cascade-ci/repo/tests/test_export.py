import unittest
from decimal import Decimal

from ledgerkit.export import summary_csv


class ExportTest(unittest.TestCase):
    def test_header_and_rows(self):
        text = summary_csv({"2026-01": {"food": Decimal("-86.12")}})
        self.assertEqual(text.splitlines(), ["month,category,total", "2026-01,food,-86.12"])


if __name__ == "__main__":
    unittest.main()
