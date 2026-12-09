"""Offline self-test (no model calls): for every task, the untouched fixture
must FAIL its check and the reference solution must PASS it.

    python3 -I evals/live-ab/selftest.py
"""

import pathlib
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import fixtures  # noqa: E402


def main():
    ok = True
    task_set = sys.argv[1] if len(sys.argv) > 1 else "all"
    for name in fixtures.task_names(task_set):
        task = fixtures.load_task(name)
        with tempfile.TemporaryDirectory(prefix="live-ab-self-") as tmp:
            ws = pathlib.Path(tmp) / "ws"
            base = fixtures.make_workspace(task, ws)
            before = fixtures.run_check(task, ws, base)
            good = not before["pass"]
            # Multi-turn tasks: the solution state after turn k must pass the
            # turn-k check and fail the next turn's check.
            for turn in range(1, len(task["turns"])):
                if not task.get("hidden_pattern_by_turn"):
                    break
                fixtures.apply_solution(task, ws, turn)
                mid = fixtures.run_check(task, ws, base, turn=turn)
                nxt = fixtures.run_check(task, ws, base, turn=turn + 1 if turn + 1 < len(task["turns"]) else None)
                good &= mid["pass"] and not nxt["pass"]
                print(f"    {name} turn {turn}: check pass={mid['pass']} next-turn check pass={nxt['pass']}")
            fixtures.apply_solution(task, ws)
            after = fixtures.run_check(task, ws, base)
        good = good and after["pass"]
        ok &= good
        print(f"{'ok ' if good else 'BAD'} {name}: fixture pass={before['pass']} "
              f"solution pass={after['pass']} solution parts="
              f"{ {k: v['pass'] for k, v in after['parts'].items()} } base={base[:10]}")
        if not after["pass"]:
            for part, value in after["parts"].items():
                if not value["pass"]:
                    print(f"    {part}: {value}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
