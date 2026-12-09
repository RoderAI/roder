import unittest

from inventory.report import report_line
from inventory.stock import days_of_cover, reorder_quantity


class ReorderTests(unittest.TestCase):
    def test_orders_up_to_lead_time_demand(self):
        self.assertEqual(reorder_quantity(on_hand=10, daily_demand=5, lead_time_days=4), 10)

    def test_safety_stock_is_added(self):
        self.assertEqual(reorder_quantity(0, 2, 3, safety_stock=4), 10)

    def test_never_negative(self):
        self.assertEqual(reorder_quantity(100, 1, 2), 0)


class CoverTests(unittest.TestCase):
    def test_whole_days(self):
        self.assertEqual(days_of_cover(17, 5), 3)

    def test_no_demand(self):
        self.assertIsNone(days_of_cover(17, 0))


class ReportTests(unittest.TestCase):
    def test_report_line(self):
        self.assertEqual(report_line("A-1", 10, 5, 4), "A-1: cover=2d order=10")
        self.assertEqual(report_line("B-2", 3, 0, 4), "B-2: cover=n/a order=0")
