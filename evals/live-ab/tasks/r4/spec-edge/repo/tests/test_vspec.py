import unittest

import vspec


class BasicsTest(unittest.TestCase):
    def test_parse(self):
        v = vspec.parse("v1.2.3-rc.1+build5")
        self.assertEqual((v.major, v.minor, v.patch, v.pre, v.build), (1, 2, 3, ("rc", "1"), "build5"))
        self.assertEqual(vspec.parse("2").minor, 0)
        with self.assertRaises(vspec.InvalidVersion):
            vspec.parse("1.2.3.4")

    def test_order(self):
        self.assertEqual(vspec.compare("1.0.0", "1.0.1"), -1)
        self.assertEqual(vspec.compare("1.0.0-rc.1", "1.0.0"), -1)
        self.assertEqual(vspec.compare("1.0", "1.0.0"), 0)
        self.assertEqual(vspec.sort_versions(["1.10.0", "1.2.0", "1.9.9"]), ["1.2.0", "1.9.9", "1.10.0"])

    def test_constraints(self):
        self.assertTrue(vspec.satisfies("1.4.0", "^1.2.3"))
        self.assertFalse(vspec.satisfies("2.0.0", "^1.2.3"))
        self.assertTrue(vspec.satisfies("1.2.9", "~1.2.3"))
        self.assertTrue(vspec.satisfies("3.1.0", "1.x || >=3"))
        self.assertTrue(vspec.satisfies("1.5.0", "1.2.3 - 2"))
        self.assertFalse(vspec.satisfies("1.5.0-beta", ">=1.0.0"))
        with self.assertRaises(vspec.InvalidConstraint):
            vspec.satisfies("1.0.0", ">=")

    def test_max_satisfying(self):
        self.assertEqual(vspec.max_satisfying(["1.0.0", "1.2.0", "2.0.0"], "^1"), "1.2.0")
        self.assertIsNone(vspec.max_satisfying(["1.0.0"], ">2"))


if __name__ == "__main__":
    unittest.main()
