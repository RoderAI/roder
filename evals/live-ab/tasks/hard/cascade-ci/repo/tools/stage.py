"""CI stage runner: `stage.py build NAME` simulates the slow, noisy artifact
build for a stage; `stage.py test NAME` runs that stage's checks."""

import hashlib
import pathlib
import random
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
TESTS = {
    "parse": "tests/test_parse.py",
    "aggregate": "tests/test_aggregate.py",
    "export": "tests/test_export.py",
    "integration": "tests/test_integration.py",
}
BUILD_SECONDS = {"lint": 4, "parse": 12, "aggregate": 12, "export": 12, "integration": 14}


def build(name):
    rng = random.Random(name)
    steps = 300
    pause = BUILD_SECONDS[name] / steps
    for i in range(steps):
        digest = hashlib.sha1(f"{name}{i}".encode()).hexdigest()
        kind = rng.choice(["compile", "link", "cache-hit", "cache-miss", "fetch", "index"])
        print(f"[{name}] {i + 1:03d}/{steps} {kind:<10} obj/{name}/{digest[:10]}.o "
              f"({rng.randint(1, 900)} KiB, {rng.randint(1, 400)} ms)", flush=True)
        if rng.random() < 0.03:
            print(f"[{name}] warning: deprecated flag -fno-legacy-{rng.randint(1, 9)} ignored", flush=True)
        time.sleep(pause)
    print(f"[{name}] build ok", flush=True)
    return 0


def lint():
    bad = []
    for path in sorted((ROOT / "ledgerkit").glob("*.py")):
        for no, line in enumerate(path.read_text().splitlines(), 1):
            if "\t" in line or line.rstrip() != line:
                bad.append(f"{path.relative_to(ROOT)}:{no}: whitespace")
    for item in bad:
        print(item)
    print("lint ok" if not bad else f"lint: {len(bad)} problems")
    return 1 if bad else 0


def test(name):
    if name == "lint":
        return lint()
    return subprocess.call([sys.executable, "-m", "unittest", "-v", TESTS[name].replace("/", ".")[:-3]], cwd=ROOT)


if __name__ == "__main__":
    action, name = sys.argv[1], sys.argv[2]
    sys.exit(build(name) if action == "build" else test(name))
