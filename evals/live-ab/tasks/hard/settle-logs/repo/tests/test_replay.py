import contextlib
import io
import unittest

from settle import replay


class ReplayTest(unittest.TestCase):
    def test_every_shard_reconciles(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = replay.main(["--quiet"])
        self.assertEqual(code, 0, "replay did not reconcile; run ./replay.sh for the log")


if __name__ == "__main__":
    unittest.main()
