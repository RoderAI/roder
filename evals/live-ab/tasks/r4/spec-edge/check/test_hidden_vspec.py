import unittest

import vspec

SAT = [
    # (version, constraint, include_prerelease, expected)
    # 3.6 full patterns
    ("1.2.3", "1.2.3", False, True), ("1.2.3", "=v1.2.3", False, True), ("1.2.3", "== 1.2.3", False, True),
    ("1.2.4", "!=1.2.3", False, True), ("1.2.3", "!=1.2.3", False, False),
    ("1.2.3", ">1.2.3", False, False), ("1.2.4", ">1.2.3", False, True), ("1.2.3", ">=1.2.3", False, True),
    ("1.2.3", "<1.2.3", False, False), ("1.2.3", "<=1.2.3", False, True), ("1.2.2", "< 1.2.3", False, True),
    # caret never narrows on leading zeros
    ("0.9.0", "^0.2.3", False, True), ("0.2.2", "^0.2.3", False, False), ("1.0.0", "^0.2.3", False, False),
    ("0.5.0", "^0.0.3", False, True), ("0.0.2", "^0.0.3", False, False), ("1.9.9", "^1.2.3", False, True),
    ("0.3.0", "~0.2.3", False, False), ("0.2.9", "~0.2.3", False, True), ("1.3.0", "~1.2.3", False, False),
    # 3.5 build ignored by comparators
    ("1.0.0+5", "=1.0.0", False, True), ("1.0.0+5", ">1.0.0", False, False), ("1.0.0+5", "<=1.0.0", False, True),
    ("1.0.0+5", "!=1.0.0", False, False),
    # 3.7 partial patterns
    ("1.2.9", "1.2", False, True), ("1.3.0", "1.2", False, False), ("1.9.0", "1", False, True),
    ("2.0.0", "=1", False, False), ("1.2.0", "!=1.2", False, False), ("1.3.0", "!=1.2", False, True),
    ("1.1.9", "!=1.2.x", False, True),
    ("1.2.9", ">1.2", False, False), ("1.3.0", ">1.2", False, True), ("1.9.9", ">1", False, False),
    ("2.0.0", ">1.x", False, True), ("1.2.0", ">=1.2", False, True), ("1.1.9", ">=1.2", False, False),
    ("1.1.9", "<1.2", False, True), ("1.2.0", "<1.2", False, False), ("1.2.9", "<=1.2", False, True),
    ("1.3.0", "<=1.2", False, False), ("1.9.9", "<=1", False, True), ("2.0.0", "<=1.x", False, False),
    ("1.9.0", "^1.2", False, True), ("1.1.0", "^1.2", False, False), ("2.0.0", "^1.2", False, False),
    ("0.9.0", "^0.2", False, True), ("0.9.9", "^0", False, True), ("1.0.0", "^0.x", False, False),
    ("1.2.9", "~1.2", False, True), ("1.3.0", "~1.2", False, False), ("1.9.0", "~1", False, True),
    ("2.0.0", "~1", False, False), ("1.9.0", "~1.x", False, True),
    ("1.5.0", "1.x.x", False, True), ("1.5.0", "1.*", False, True), ("1.5.0", "1.X", False, True),
    # star
    ("9.9.9", "*", False, True), ("9.9.9", "", False, True), ("9.9.9", "   ", False, True),
    ("9.9.9", ">=*", False, True), ("9.9.9", "<=x", False, True), ("9.9.9", "^*", False, True),
    ("9.9.9", "~*", False, True), ("9.9.9", "=*", False, True),
    ("9.9.9", ">*", False, False), ("9.9.9", "<*", False, False), ("9.9.9", "!=*", False, False),
    ("1.0.0-rc.1", "*", False, False), ("1.0.0-rc.1", "*", True, True), ("1.0.0-rc.1", "", True, True),
    # 3.2 AND, 3.1 OR
    ("1.5.0", ">=1.2.0 <2.0.0", False, True), ("1.5.0", ">=1.2.0, <2.0.0", False, True),
    ("2.0.0", ">=1.2.0,<2.0.0", False, False), ("1.5.0", ">= 1.2.0 , < 2.0.0", False, True),
    ("3.0.0", "1.x || 3.x", False, True), ("2.5.0", "1.x||3.x", False, False),
    ("2.5.0", "<1.0.0 || >=2.5.0 <2.6.0", False, True),
    # 3.9 hyphen ranges
    ("1.2.0", "1.2 - 2", False, True), ("2.9.9", "1.2 - 2", False, True), ("3.0.0", "1.2 - 2", False, False),
    ("1.1.9", "1.2 - 2", False, False), ("2.3.4", "1.2.3 - 2.3.4", False, True),
    ("2.3.5", "1.2.3 - 2.3.4", False, False), ("2.3.9", "1.2.3 - 2.3", False, True),
    ("2.4.0", "1.2.3 - 2.3", False, False), ("0.0.1", "* - 2", False, True), ("9.0.0", "1 - *", False, True),
    ("0.9.0", "1 - *", False, False), ("1.5.0", "1.0.0 - 2.0.0 !=1.5.0", False, False),
    ("1.6.0", "1.0.0 - 2.0.0 !=1.5.0", False, True),
    # 3.10 pre-release opt-in, 3.8 derived bounds
    ("1.5.0-beta", ">=1.0.0", False, False), ("1.5.0-beta", ">=1.0.0", True, True),
    ("2.5.0-beta", ">=1.0.0-0 <3.0.0", False, True), ("2.5.0-beta", ">=1.0.0 <3.0.0-0", False, True),
    ("1.2.3-beta.2", "^1.2.3-beta.1", False, True), ("1.4.0-alpha", "^1.2.3-beta.1", False, True),
    ("2.0.0-alpha", "^1.2.3-beta.1", False, False), ("2.0.0-rc.1", "^1.2.3", True, False),
    ("2.0.0-rc.1", "1.x", True, False), ("2.0.0-rc.1", "<2.0.0", True, True),
    ("2.0.0-rc.1", ">=1.0.0-0 <2.0.0", False, True), ("1.3.0-rc.1", "~1.2.3", True, False),
    ("1.3.0-rc.1", "<=1.2", True, False), ("3.0.0-rc.1", "1.2 - 2", True, False),
    ("2.0.0-rc.1", "1.0.0 - 2.0.0", True, True), ("2.0.0-rc.1", "1.0.0-a - 2.0.0", False, True),
    ("2.0.0-rc.1", "1.0.0 - 2.0.0-rc.2", False, True), ("2.0.0-rc.3", "1.0.0 - 2.0.0-rc.2", False, False),
    ("1.2.0-beta", "1.2", True, False), ("1.2.1-beta", "1.2", True, True), ("1.2.1-beta", "1.2", False, False),
    ("1.3.0-beta", ">1.2", True, False), ("1.2.0-beta", "<1.2", True, True), ("1.2.0-beta", ">=1.2", True, False),
    # opt-in is per alternative
    ("1.5.0-beta", "1.x || >=3.0.0-0", False, False), ("3.5.0-beta", "1.x || >=3.0.0-0", False, True),
    ("1.0.0-RC.1", "=1.0.0-rc.1", False, True), ("1.0.0-rc.1", "!=1.0.0-RC.1", False, False),
    ("1.0.0-rc.2", "!=1.0.0-rc.1", False, True), ("1.0.0-rc.1", ">1.0.0-beta", False, True),
    ("1.0.0-alpha", ">1.0.0-beta", False, False), ("1.0.0", ">1.0.0-beta", False, True),
]

BAD_CONSTRAINTS = [">=", "1.x ||", "|| 1.x", "1.x.3", "*.1", "1.2-beta", "=1.0.0+5", "1.2.3 -", "- 1.2.3",
                   "1.2.3 - >=2", ">=1 - 2", "01.2.3", "1.02", ">>1", "=>1", "1.0.0-01", "^", "1.2.3.4", "~> 1",
                   "1.0.0 || || 2.0.0", "abc", "1.0.0 -2.0.0"]
BAD_VERSIONS = ["", "v", "1.2.3.4", "01.2.3", "1.02.3", "1.2.03", "1.0.0-", "1.0.0+", "1.0.0-01", "1.0.0-a..b",
                "1. 2", "=1.2.3", "vv1.2.3", "1.x", "*", "1.0.0-a_b", "1.0.0+a+b", "-1.0.0", "1..0"]
ASCENDING = ["0.0.0-0", "0.0.0", "0.9.9", "1.0.0-0", "1.0.0-1", "1.0.0-2", "1.0.0-10", "1.0.0-10.a", "1.0.0-a",
             "1.0.0-a.1", "1.0.0-a.b", "1.0.0-B", "1.0.0-b.2", "1.0.0-rc.1", "1.0.0", "1.0.0+0", "1.0.0+2",
             "1.0.0+10", "1.0.1-alpha", "1.0.1", "1.1.0", "1.10.0", "2.0.0"]


class HiddenVspecTest(unittest.TestCase):
    def test_satisfies_table(self):
        wrong = []
        for version, constraint, include, expected in SAT:
            try:
                got = vspec.satisfies(version, constraint, include_prerelease=include)
            except Exception as err:  # noqa: BLE001 - reported with the case
                got = f"{type(err).__name__}: {err}"
            if got is not expected:
                wrong.append((version, constraint, include, expected, got))
        self.assertEqual(wrong, [], f"{len(wrong)} of {len(SAT)} cases wrong")

    def test_invalid_constraints(self):
        accepted = []
        for constraint in BAD_CONSTRAINTS:
            try:
                vspec.satisfies("1.0.0", constraint)
            except vspec.InvalidConstraint:
                continue
            except Exception as err:  # noqa: BLE001
                accepted.append((constraint, type(err).__name__))
                continue
            accepted.append((constraint, "accepted"))
        self.assertEqual(accepted, [])

    def test_invalid_versions(self):
        accepted = []
        for text in BAD_VERSIONS:
            try:
                vspec.parse(text)
            except vspec.InvalidVersion:
                continue
            except Exception as err:  # noqa: BLE001
                accepted.append((text, type(err).__name__))
                continue
            accepted.append((text, "accepted"))
        self.assertEqual(accepted, [])
        with self.assertRaises(vspec.InvalidVersion):
            vspec.satisfies("1.x", "*")
        self.assertTrue(issubclass(vspec.InvalidVersion, ValueError))
        self.assertTrue(issubclass(vspec.InvalidConstraint, ValueError))

    def test_parse_fields(self):
        v = vspec.parse("  V1.2-beta.3+007 ")
        self.assertEqual((v.major, v.minor, v.patch, v.pre, v.build, v.text), (1, 2, 0, ("beta", "3"), "007", "  V1.2-beta.3+007 "))
        v = vspec.parse("10.20.30")
        self.assertEqual((v.major, v.minor, v.patch, v.pre, v.build), (10, 20, 30, (), None))
        self.assertEqual(vspec.parse("1.0.0-0a.x-y").pre, ("0a", "x-y"))
        self.assertEqual(vspec.parse("1.0.0+01.2").build, "01.2")

    def test_total_order(self):
        for i, low in enumerate(ASCENDING):
            for high in ASCENDING[i + 1:]:
                self.assertEqual(vspec.compare(low, high), -1, (low, high))
                self.assertEqual(vspec.compare(high, low), 1, (high, low))
        self.assertEqual(vspec.sort_versions(list(reversed(ASCENDING))), ASCENDING)

    def test_equal_versions(self):
        for a, b in (("1", "1.0.0"), ("v1.0", "1.0.0"), ("1.0.0+abc", "1.0.0"), ("1.0.0+1.2", "1.0.0+x"),
                     ("1.0.0-RC.1", "1.0.0-rc.1"), ("1.0.0+007", "1.0.0+7"), ("1.0.0+2a", "1.0.0")):
            self.assertEqual(vspec.compare(a, b), 0, (a, b))
        self.assertEqual(vspec.compare("1.0.0+0", "1.0.0+abc"), 1)
        self.assertEqual(vspec.compare(vspec.parse("1.0.0"), "1.0.1"), -1)
        self.assertEqual(vspec.sort_versions(["1.0.0+abc", "v1", "0.9", "1.0.0"]), ["0.9", "1.0.0+abc", "v1", "1.0.0"])

    def test_max_satisfying(self):
        versions = ["1.0.0", "1.2.0+1", "1.2.0", "1.2.0+3", "1.2.0+abc", "1.3.0-rc.1", "2.0.0-rc.1", "0.9.0"]
        self.assertEqual(vspec.max_satisfying(versions, "^1"), "1.2.0+3")
        self.assertEqual(vspec.max_satisfying(versions, "^1", include_prerelease=True), "1.3.0-rc.1")
        self.assertEqual(vspec.max_satisfying(versions, "<=1.2.0"), "1.2.0+3")
        self.assertEqual(vspec.max_satisfying(versions, ">=1.0.0-0"), "2.0.0-rc.1")
        self.assertEqual(vspec.max_satisfying(versions, ">=1.0.0-0 <2.0.0-0 || 2.x"), "1.3.0-rc.1")
        self.assertEqual(vspec.max_satisfying(versions, "*", include_prerelease=True), "2.0.0-rc.1")
        self.assertEqual(vspec.max_satisfying(["v1.0", "1.0.0", "1.0.0+abc"], "1"), "v1.0")
        self.assertEqual(vspec.max_satisfying(["1.0.0+abc", "1"], "1"), "1.0.0+abc")
        self.assertIsNone(vspec.max_satisfying(versions, ">2"))
        self.assertIsNone(vspec.max_satisfying([], "*"))
        with self.assertRaises(vspec.InvalidVersion):
            vspec.max_satisfying(["1.0.0", "nope"], ">=5")
        with self.assertRaises(vspec.InvalidConstraint):
            vspec.max_satisfying([], "1.x.3")


if __name__ == "__main__":
    unittest.main()
