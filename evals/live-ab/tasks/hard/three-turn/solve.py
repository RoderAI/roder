"""Reference solution for three-turn (self-test only). `turn` selects the
state after that turn; None means the final state."""

PLAN_T1 = '''"""Task ordering."""

import heapq


class UnknownDependency(ValueError):
    def __init__(self, task, dependency):
        super().__init__(f"{task} depends on unknown task {dependency}")
        self.task = task
        self.dependency = dependency


def _index(tasks):
    by_id = {t.id: t for t in tasks}
    for t in tasks:
        for dep in t.deps:
            if dep not in by_id:
                raise UnknownDependency(t.id, dep)
    return by_id


def plan(tasks):
    by_id = _index(tasks)
    waiting = {t.id: set(t.deps) for t in tasks}
    users = {t.id: [] for t in tasks}
    for t in tasks:
        for dep in set(t.deps):
            users[dep].append(t.id)
    ready = [(-t.priority, t.duration, t.id) for t in tasks if not waiting[t.id]]
    heapq.heapify(ready)
    order = []
    while ready:
        _, _, tid = heapq.heappop(ready)
        order.append(tid)
        for user in users[tid]:
            waiting[user].discard(tid)
            if not waiting[user]:
                u = by_id[user]
                heapq.heappush(ready, (-u.priority, u.duration, u.id))
    __CYCLE__
    return order
'''

CYCLE = '''if len(order) < len(tasks):
        raise CycleError(_find_cycle(by_id, set(by_id) - set(order)))'''

T2_EXTRA = '''

class CycleError(ValueError):
    def __init__(self, cycle):
        super().__init__("cycle " + " -> ".join(cycle))
        self.cycle = cycle


def _find_cycle(by_id, remaining):
    def path_back(start):
        stack = [(start, [start])]
        seen = set()
        while stack:
            node, path = stack.pop()
            for dep in sorted(by_id[node].deps, reverse=True):
                if dep == start:
                    return path + [start]
                if dep in remaining and dep not in seen:
                    seen.add(dep)
                    stack.append((dep, path + [dep]))
        return None

    for start in sorted(remaining):
        cycle = path_back(start)
        if cycle:
            return cycle
    raise AssertionError("no cycle found")


def critical_path(tasks):
    order = plan(tasks)
    by_id = {t.id: t for t in tasks}
    best = {}
    for tid in order:
        t = by_id[tid]
        options = [best[d] for d in t.deps]
        if options:
            top = max(o[0] for o in options)
            prev = min(o[1] for o in options if o[0] == top)
            best[tid] = (top + t.duration, prev + [tid])
        else:
            best[tid] = (t.duration, [tid])
    if not best:
        return 0, []
    top = max(v[0] for v in best.values())
    return top, min(v[1] for v in best.values() if v[0] == top)
'''

MAIN = '''"""Command line: python3 -m sched FILE.json [--critical] [--format json]."""

import argparse
import json
import sys

from sched.load import load_tasks
from sched.plan import CycleError, UnknownDependency, critical_path, plan


def main(argv=None):
    p = argparse.ArgumentParser(prog="python3 -m sched")
    p.add_argument("file")
    p.add_argument("--critical", action="store_true")
    p.add_argument("--format", choices=("text", "json"), default="text")
    args = p.parse_args(argv)
    tasks = load_tasks(args.file)
    by_id = {t.id: t for t in tasks}
    try:
        if args.critical:
            total, ids = critical_path(tasks)
            if args.format == "json":
                print(json.dumps({"critical_path": ids, "total": total}))
            else:
                print(f"critical path: {' -> '.join(ids)} ({total}m)")
        else:
            ids = plan(tasks)
            if args.format == "json":
                print(json.dumps({"plan": ids}))
            else:
                for n, tid in enumerate(ids, 1):
                    print(f"{n}. {tid} ({by_id[tid].duration}m)")
    except CycleError as err:
        print(f"error: cycle {' -> '.join(err.cycle)}", file=sys.stderr)
        return 2
    except UnknownDependency as err:
        print(f"error: {err.task} depends on unknown task {err.dependency}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
'''


def apply(ws, turn=None):
    turn = turn or 3
    if turn == 1:
        text = PLAN_T1.replace("    __CYCLE__\n", "")
    else:
        text = PLAN_T1.replace("__CYCLE__", CYCLE) + T2_EXTRA
    (ws / "sched" / "plan.py").write_text(text)
    if turn >= 3:
        (ws / "sched" / "__main__.py").write_text(MAIN)
        with open(ws / "README.md", "a") as fh:
            fh.write("\n## Command line\n\n    python3 -m sched FILE.json [--critical] [--format json]\n")
