import unittest

from inventory.report import report_line
from inventory.stock import days_of_cover, reorder_quantity


class HiddenSlowCi(unittest.TestCase):
    def test_reorder(self):
        self.assertEqual(reorder_quantity(0, 3, 7), 21)
        self.assertEqual(reorder_quantity(5, 3, 1, safety_stock=2), 0)
        self.assertEqual(reorder_quantity(5, 3, 1, safety_stock=3), 1)

    def test_cover(self):
        self.assertEqual(days_of_cover(0, 4), 0)
        self.assertIsNone(days_of_cover(0, 0))

    def test_report(self):
        self.assertEqual(report_line("C", 9, 2, 5, 1), "C: cover=4d order=2")
