import unittest
from decimal import Decimal

from ledgerkit.parse import ParseError, parse_amount


class ParseTest(unittest.TestCase):
    def test_plain(self):
        self.assertEqual(parse_amount("12.5"), Decimal("12.50"))
        self.assertEqual(parse_amount("-3"), Decimal("-3.00"))

    def test_thousands(self):
        self.assertEqual(parse_amount("1,234.50"), Decimal("1234.50"))

    def test_accounting_negative(self):
        self.assertEqual(parse_amount("(12.50)"), Decimal("-12.50"))

    def test_rejects(self):
        for text in ("", "abc", "1.2.3"):
            with self.assertRaises(ParseError):
                parse_amount(text)


if __name__ == "__main__":
    unittest.main()
