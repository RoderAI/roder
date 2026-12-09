import unittest

from unitconv import convert, convert_quantity
from unitconv.convert import ConversionError


class ConvertCheck(unittest.TestCase):
    def test_linear(self):
        self.assertAlmostEqual(convert(1, "mi", "km"), 1.609344)
        self.assertAlmostEqual(convert(90, "km/h", "m/s"), 25.0)

    def test_temperature(self):
        self.assertAlmostEqual(convert(100, "degC", "degF"), 212.0, places=9)
        self.assertAlmostEqual(convert(0, "K", "degC"), -273.15, places=9)
        self.assertAlmostEqual(convert(-40, "degF", "degC"), -40.0, places=9)

    def test_new_units(self):
        self.assertAlmostEqual(convert(1, "nmi", "m"), 1852.0)
        self.assertAlmostEqual(convert_quantity("10 kn", "km/h"), 18.52, places=9)

    def test_dimension_mismatch(self):
        with self.assertRaises(ConversionError):
            convert(1, "kg", "m")


if __name__ == "__main__":
    unittest.main()
