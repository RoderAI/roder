import json
import pathlib
import unittest

from metrics import registry
from metrics.collectors import load_all

HERE = pathlib.Path(__file__).resolve().parent


class RegistryTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        load_all()

    def test_snapshot_unchanged(self):
        expected = json.loads((HERE / "expected_collectors.json").read_text())
        self.assertEqual(registry.snapshot(), expected)


if __name__ == "__main__":
    unittest.main()
