import unittest

from shop.cart import Cart
from shop.invoice import Invoice
from shop.report import sales_report


def sample_cart():
    cart = Cart()
    cart.add("widget", 1999, 3)
    cart.add("gizmo", 123456)
    return cart


class CartTests(unittest.TestCase):
    def test_describe(self):
        self.assertEqual(
            sample_cart().describe(),
            "3 x widget @ $19.99\n1 x gizmo @ $1,234.56\ntotal $1,294.53",
        )


class InvoiceTests(unittest.TestCase):
    def test_render(self):
        inv = Invoice("INV-7", sample_cart(), discount_cents=4453)
        self.assertEqual(
            inv.render(),
            "Invoice INV-7\nSubtotal: $1,250.00\nDiscount: -$44.53\nTax: $250.00\nTotal: $1,500.00",
        )


class ReportTests(unittest.TestCase):
    def test_report(self):
        a = Invoice("A", sample_cart())
        b = Invoice("B", Cart())
        self.assertEqual(
            sales_report("2026-12-07", [a, b]),
            "Sales for 2026-12-07\n  A: $1,553.44\n  B: $0.00\n  TOTAL: $1,553.44",
        )


if __name__ == "__main__":
    unittest.main()
