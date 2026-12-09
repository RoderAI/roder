import unittest

from timeparse import format_duration, parse_duration


class HiddenNoisyLog(unittest.TestCase):
    def test_days(self):
        self.assertEqual(parse_duration("1d"), 86400)
        self.assertEqual(parse_duration("3d4h5m6s"), 3 * 86400 + 4 * 3600 + 5 * 60 + 6)

    def test_format_days(self):
        self.assertEqual(format_duration(86400 + 61), "1d1m1s")
        self.assertEqual(format_duration(0), "0s")

    def test_rejects_bad_input(self):
        for bad in ("", "5x", "1m1h", "h"):
            with self.assertRaises(ValueError):
                parse_duration(bad)
