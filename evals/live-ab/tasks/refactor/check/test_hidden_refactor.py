import unittest

from shop.money import format_money


class HiddenRefactor(unittest.TestCase):
    def test_format_money(self):
        self.assertEqual(format_money(0), "$0.00")
        self.assertEqual(format_money(5), "$0.05")
        self.assertEqual(format_money(-5), "-$0.05")
        self.assertEqual(format_money(123456789), "$1,234,567.89")
        self.assertEqual(format_money(-100000), "-$1,000.00")
