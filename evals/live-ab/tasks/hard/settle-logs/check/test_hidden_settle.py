import contextlib
import hashlib
import io
import json
import pathlib
import tempfile
import unittest

from settle import dedupe, rates, replay



class _NullLog:
    def __getattr__(self, name):
        return lambda *a, **k: None


class HiddenSettleTest(unittest.TestCase):
    def test_digest_is_over_raw_bytes(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "t.json"
            raw = b'{\r\n  "a": 1\r\n}\r\n'
            path.write_bytes(raw)
            self.assertEqual(rates.file_digest(path), hashlib.sha256(raw).hexdigest())
            raw = b'{"b": 2}\n'
            path.write_bytes(raw)
            self.assertEqual(rates.file_digest(path), hashlib.sha256(raw).hexdigest())

    def test_tampered_table_still_falls_back(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = pathlib.Path(tmp)
            (d / "XYZ.v2.json").write_text('{"currency": "XYZ", "version": "v2", "usd_per_unit": "2"}\n')
            (d / "XYZ.v1.json").write_text('{"currency": "XYZ", "version": "v1", "usd_per_unit": "1"}\n')
            (d / "manifest.json").write_text(json.dumps({"XYZ.v2.json": "0" * 64}))
            book = rates.RateBook(d, _NullLog())
            self.assertEqual(str(book.rate("XYZ", "00:00:00")), "1")

    def test_dedupe_is_per_shard(self):
        d = dedupe.Deduper(_NullLog())
        self.assertTrue(d.accept({"id": "E1", "shard": 1}, "00:00:00"))
        self.assertTrue(d.accept({"id": "E1", "shard": 2}, "00:00:00"))
        self.assertFalse(d.accept({"id": "E1", "shard": 1}, "00:00:00"))
        self.assertFalse(d.accept({"id": "E1", "shard": 2}, "00:00:00"))
        self.assertTrue(d.accept({"id": "E2", "shard": 1}, "00:00:00"))

    def test_full_replay_reconciles(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(replay.main(["--quiet"]), 0)


if __name__ == "__main__":
    unittest.main()
