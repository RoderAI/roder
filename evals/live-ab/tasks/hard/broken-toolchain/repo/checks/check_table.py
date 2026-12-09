import csv
import pathlib
import unittest

from unitconv._table import UNITS

ROOT = pathlib.Path(__file__).resolve().parent.parent


class TableCheck(unittest.TestCase):
    def test_table_covers_csv(self):
        with open(ROOT / "data" / "units.csv", newline="") as fh:
            symbols = [row["symbol"] for row in csv.DictReader(fh)]
        self.assertEqual(sorted(UNITS), sorted(symbols))


if __name__ == "__main__":
    unittest.main()
