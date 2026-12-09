import json
import pathlib
import unittest

from metrics import registry
from metrics.collectors import MODULES, load_all

WS = pathlib.Path.cwd()


class HiddenMigrationTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        load_all()

    def test_snapshot(self):
        expected = json.loads((WS / "tests" / "expected_collectors.json").read_text())
        self.assertEqual(len(expected), 270)
        self.assertEqual(registry.snapshot(), expected)
        for c in registry.all_collectors().values():
            self.assertIsInstance(c.unit, registry.Unit)

    def test_no_legacy_calls_left(self):
        self.assertEqual(len(MODULES), 90)
        for name in MODULES:
            text = (WS / "metrics" / "collectors" / f"{name}.py").read_text()
            self.assertNotIn("register", text, name)
        self.assertFalse(hasattr(registry, "register"), "registry.register still exists")
        self.assertFalse(hasattr(registry, "_LEGACY_UNITS"), "legacy unit table still exists")

    def test_decorator_still_validates(self):
        with self.assertRaises(TypeError):
            registry.collector("hidden.bad", unit="ms")(lambda: 1)


if __name__ == "__main__":
    unittest.main()
