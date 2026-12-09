"""Print a counterbalanced run order as shell commands (one trial per line).

    python3 -I evals/live-ab/schedule.py --arm base=/path/roder-base \
        --arm new=/path/roder-new --reps 3 > /tmp/live-ab-plan.sh

    # three arms; per-arm extra run.py arguments
    python3 -I evals/live-ab/schedule.py --set hard --reps 3 \
        --arm base=/path/roder-base --arm new=/path/roder-r3 \
        --arm meter=/path/roder-r3 --arm-args "meter=--extra-config meter.toml"

Within each rep the task order is shuffled (fixed seed). The arms of one
(task, rep) run back to back: with two arms the order alternates per
(rep, task); with more arms it rotates (Latin square: for each task the starting arm
moves by one per rep, so over as many reps as arms each arm starts once), so drift in backend latency or load is spread over
every arm. Pipe the output to `sh -e` or run the lines one at a time; trials
must run sequentially (shared OAuth refresh).
"""

import argparse
import pathlib
import random
import shlex
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import fixtures  # noqa: E402


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--arm", action="append", required=True, help="LABEL=BINARY; two or more")
    p.add_argument("--arm-args", action="append", default=[], help="LABEL=ARGS: extra run.py args for one arm")
    p.add_argument("--reps", type=int, default=3)
    p.add_argument("--set", default="default", choices=("default", "hard", "r4", "all"), help="task set")
    p.add_argument("--tasks", nargs="*", default=None)
    p.add_argument("--seed", type=int, default=20261207)
    p.add_argument("--extra", default="", help="extra args appended to every run.py call")
    args = p.parse_args()
    arms = [a.split("=", 1) for a in args.arm]
    if len(arms) < 2 or any(len(a) != 2 for a in arms):
        sys.exit("give at least two --arm LABEL=BINARY")
    arm_args = dict(a.split("=", 1) for a in args.arm_args)
    tasks = args.tasks or fixtures.task_names(args.set)
    rng = random.Random(args.seed)
    run = HERE / "run.py"
    n = 0
    for rep in range(1, args.reps + 1):
        order = tasks[:]
        rng.shuffle(order)
        for index, task in enumerate(order):
            if len(arms) == 2:
                pair = arms if (rep + index) % 2 == 0 else arms[::-1]
            else:
                # Latin square per task: over len(arms) reps each arm starts once.
                start = (rep - 1 + tasks.index(task)) % len(arms)
                pair = arms[start:] + arms[:start]
            for label, binary in pair:
                n += 1
                cmd = ["python3", "-I", str(run), "--binary", binary, "--arm", label,
                       "--task", task, "--rep", str(rep)]
                extra = " ".join(x for x in (arm_args.get(label, ""), args.extra) if x)
                print(shlex.join(cmd) + (f" {extra}" if extra else ""))
    print(f"# {n} trials", file=sys.stderr)


if __name__ == "__main__":
    main()
