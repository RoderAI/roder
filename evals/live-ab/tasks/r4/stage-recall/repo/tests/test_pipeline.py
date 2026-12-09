import pathlib
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))

import verify  # noqa: E402


class GoldenTest(unittest.TestCase):
    def test_every_stage_matches_the_golden_output(self):
        for stage in verify.STAGES:
            with self.subTest(stage=stage):
                self.assertIsNone(verify.check(stage) and f"{stage} differs; run ./verify.sh for the details")


if __name__ == "__main__":
    unittest.main()
