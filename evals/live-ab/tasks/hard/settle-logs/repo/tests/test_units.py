import unittest
from decimal import Decimal

from settle.convert import signed, to_usd


class ConvertTest(unittest.TestCase):
    def test_half_up(self):
        self.assertEqual(to_usd("1.005", Decimal("1")), Decimal("1.01"))
        self.assertEqual(to_usd("-1.005", Decimal("1")), Decimal("-1.01"))

    def test_refund_is_negative(self):
        self.assertEqual(signed({"amount": "3.50", "kind": "refund"}), Decimal("-3.50"))
        self.assertEqual(signed({"amount": "3.50", "kind": "charge"}), Decimal("3.50"))


if __name__ == "__main__":
    unittest.main()
