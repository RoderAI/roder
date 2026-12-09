import unittest

from unitconv.parse import ParseError, parse_quantity


class ParseCheck(unittest.TestCase):
    def test_plain(self):
        self.assertEqual(parse_quantity("12 km"), (12.0, "km"))
        self.assertEqual(parse_quantity("-3.5degC"), (-3.5, "degC"))

    def test_scientific(self):
        self.assertEqual(parse_quantity("1.5e3 m/s"), (1500.0, "m/s"))
        self.assertEqual(parse_quantity(".5 h"), (0.5, "h"))

    def test_rejects(self):
        for text in ("km", "12", "12 parsec", "1..2 m"):
            with self.assertRaises(ParseError):
                parse_quantity(text)


if __name__ == "__main__":
    unittest.main()
