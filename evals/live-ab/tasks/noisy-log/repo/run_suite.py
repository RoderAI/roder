"""Conformance suite for timeparse. Prints one line per check, then details of
any failures, then a summary. Exit status 0 only if every check passes."""

import random
import sys
import traceback

from timeparse import format_duration, parse_duration

UNITS = (("h", 3600, 23), ("m", 60, 59), ("s", 1, 59))
TOTAL = 3000
DAY_CHECK = 1417


def make_checks():
    rng = random.Random(20261207)
    checks = []
    for index in range(1, TOTAL + 1):
        if index == DAY_CHECK:
            checks.append(("parse", "2d3h", 2 * 86400 + 3 * 3600))
            continue
        kind = rng.choice(("parse", "parse", "format", "roundtrip"))
        used = [(u, rng.randint(1, top)) for u, _, top in UNITS if rng.random() < 0.6] or [("s", rng.randint(1, 59))]
        text = "".join(f"{n}{u}" for u, n in used)
        size = {u: secs for u, secs, _ in UNITS}
        seconds = sum(n * size[u] for u, n in used)
        if kind == "parse":
            checks.append(("parse", text, seconds))
        elif kind == "format":
            checks.append(("format", seconds, text))
        else:
            checks.append(("roundtrip", seconds, seconds))
    return checks


def run_check(kind, arg, expected):
    if kind == "parse":
        actual = parse_duration(arg)
    elif kind == "format":
        actual = format_duration(arg)
    else:
        actual = parse_duration(format_duration(arg))
    return actual == expected, actual


def main():
    failures = []
    checks = make_checks()
    for index, (kind, arg, expected) in enumerate(checks, start=1):
        label = f"check {index:04d}/{TOTAL} {kind}({arg!r})"
        try:
            ok, actual = run_check(kind, arg, expected)
            detail = None if ok else f"expected {expected!r}, got {actual!r}"
        except Exception:
            ok, detail = False, traceback.format_exc()
        print(f"{label:<48} ... {'ok' if ok else 'FAIL'}")
        if not ok:
            failures.append((label, detail))
    print()
    if failures:
        print("=" * 70)
        print("FAILURES")
        print("=" * 70)
        for label, detail in failures:
            print(label)
            print("    " + detail.replace("\n", "\n    "))
    print("-" * 70)
    print(f"{len(checks) - len(failures)} passed, {len(failures)} failed")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
