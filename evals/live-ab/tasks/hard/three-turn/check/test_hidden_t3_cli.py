import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

WS = pathlib.Path.cwd()


def run(*args):
    env = {**os.environ, "PYTHONPATH": str(WS)}
    return subprocess.run([sys.executable, "-m", "sched", *args], cwd=WS, env=env,
                          capture_output=True, text=True, timeout=60)


class HiddenT3Test(unittest.TestCase):
    def test_text_plan(self):
        out = run("examples/release.json")
        self.assertEqual(out.returncode, 0, out.stderr)
        lines = out.stdout.strip().splitlines()
        self.assertEqual(lines[0], "1. fetch (3m)")
        self.assertEqual(lines[1], "2. lint (2m)")
        self.assertEqual(lines[-1], "9. publish (2m)")

    def test_critical(self):
        out = run("examples/release.json", "--critical")
        self.assertEqual(out.stdout.strip(), "critical path: fetch -> codegen -> compile -> package -> e2e -> publish (43m)")
        out = run("examples/release.json", "--critical", "--format", "json")
        self.assertEqual(json.loads(out.stdout), {"critical_path": ["fetch", "codegen", "compile", "package", "e2e", "publish"], "total": 43})
        out = run("examples/release.json", "--format", "json")
        self.assertEqual(json.loads(out.stdout)["plan"][:3], ["fetch", "lint", "docs"])

    def test_errors(self):
        with tempfile.TemporaryDirectory() as tmp:
            bad = pathlib.Path(tmp) / "cycle.json"
            bad.write_text(json.dumps([{"id": "b", "duration": 1, "deps": ["a"]}, {"id": "a", "duration": 1, "deps": ["b"]}]))
            out = run(str(bad))
            self.assertEqual(out.returncode, 2)
            self.assertIn("error: cycle a -> b -> a", out.stderr)
            bad.write_text(json.dumps([{"id": "a", "duration": 1, "deps": ["ghost"]}]))
            out = run(str(bad))
            self.assertEqual(out.returncode, 2)
            self.assertIn("error: a depends on unknown task ghost", out.stderr)

    def test_readme(self):
        self.assertIn("python3 -m sched", (WS / "README.md").read_text())


if __name__ == "__main__":
    unittest.main()
