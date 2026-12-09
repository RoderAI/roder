import unittest

from quota.plans import UnknownPlan, resolve_plan


class HiddenPlansTest(unittest.TestCase):
    def test_canonical_names_and_aliases(self):
        for given, want in (("free", "free"), ("Team", "team"), ("SCALE", "scale"), ("enterprise", "enterprise"),
                            ("pro", "team"), ("PRO", "team"), ("Business", "scale"), ("  Team ", "team"), (" pro\n", "team")):
            self.assertEqual(resolve_plan(given), want, given)

    def test_unknown(self):
        for given in ("", "premium", "teams", "free tier"):
            with self.assertRaises(UnknownPlan) as ctx:
                resolve_plan(given)
            self.assertEqual(ctx.exception.name, given)
        self.assertTrue(issubclass(UnknownPlan, ValueError))


if __name__ == "__main__":
    unittest.main()
