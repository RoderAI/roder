"""Multi-arm analysis for task sets where runs can fail and compact (round 4).

    python3 -I evals/live-ab/analyze_r4.py --arms base new meter \
        [--results evals/live-ab/results/results.jsonl] [--tasks r4/...] [--out report.md]

Reports, for every pair of arms:

- pass rate: counts, Fisher's exact test on the pooled 2x2 table (two-sided),
  and the paired exact sign test on (task, rep) pairs where the arms disagree
  (McNemar's exact test);
- numeric metrics: per-arm mean +- SD, mean paired difference and the paired
  sign-flip permutation p-value from analyze.py.

Then the pass count per task and arm, the pass rate split by whether the run
compacted, and one line per run with its compactions (provider-reported
prompt before and after the first one), failures after the first compaction,
the longest failure streak and the failure notices.
"""

import argparse
import itertools
import math
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import analyze as A  # noqa: E402

METRICS = [
    ("wall_s", "wall time (s)"),
    ("model_calls", "model calls"),
    ("tool_calls", "tool calls"),
    ("input_tokens", "input tokens"),
    ("uncached_input_tokens", "uncached input tokens"),
    ("cache_share", "cached share of input"),
    ("output_tokens", "output tokens"),
    ("peak_prompt_tokens", "peak prompt tokens"),
    ("compactions", "compactions"),
    ("post_compaction_tool_errors", "tool errors after first compaction"),
    ("tool_errors", "tool results with is_error"),
    ("max_consecutive_tool_errors", "longest failure streak"),
    ("failure_continuations", "failure-streak continuations"),
    ("failure_notice_messages", "failure notices / continuation prompts"),
    ("timed_out", "timed out"),
]


def fisher_exact(a, b, c, d):
    """Two-sided Fisher exact p for the table [[a, b], [c, d]]."""
    row1, row2, col1, n = a + b, c + d, a + c, a + b + c + d
    if n == 0:
        return None

    def prob(x):
        return math.comb(row1, x) * math.comb(row2, col1 - x) / math.comb(n, col1)

    observed = prob(a)
    lo, hi = max(0, col1 - row2), min(row1, col1)
    return min(1.0, sum(p for p in (prob(x) for x in range(lo, hi + 1)) if p <= observed * (1 + 1e-9)))


def sign_test(wins, losses):
    """Two-sided exact binomial (McNemar exact) on the discordant pairs."""
    n = wins + losses
    if n == 0:
        return 1.0
    tail = sum(math.comb(n, k) for k in range(0, min(wins, losses) + 1)) / 2 ** n
    return min(1.0, 2 * tail)


def runs(latest, arm, tasks=None):
    return [rec for (a, t, _), rec in sorted(latest.items()) if a == arm and (not tasks or t in tasks)]


def pass_section(latest, arms, tasks):
    out = ["## Pass rate", "", "| Arm | passed / runs | rate | timed out |", "| --- | ---: | ---: | ---: |"]
    for arm in arms:
        rs = runs(latest, arm, tasks)
        passed = sum(bool(r["pass"]) for r in rs)
        rate = f"{passed / len(rs):.0%}" if rs else "-"
        out.append(f"| {arm} | {passed} / {len(rs)} | {rate} | {sum(bool(r.get('timed_out')) for r in rs)} |")
    out += ["", "| Comparison | pooled 2x2 (pass/fail) | Fisher exact p | pairs | B only / A only passed | exact sign p |",
            "| --- | --- | ---: | ---: | ---: | ---: |"]
    for a, b in itertools.combinations(arms, 2):
        ra, rb = runs(latest, a, tasks), runs(latest, b, tasks)
        pa, pb = sum(bool(r["pass"]) for r in ra), sum(bool(r["pass"]) for r in rb)
        p = fisher_exact(pa, len(ra) - pa, pb, len(rb) - pb)
        keys = sorted({(t, r) for (arm, t, r) in latest if arm in (a, b) and (not tasks or t in tasks)})
        pairs = [(latest.get((a, t, r)), latest.get((b, t, r))) for t, r in keys]
        pairs = [(x, y) for x, y in pairs if x and y]
        b_only = sum(1 for x, y in pairs if y["pass"] and not x["pass"])
        a_only = sum(1 for x, y in pairs if x["pass"] and not y["pass"])
        out.append(f"| {b} (B) vs {a} (A) | {a} {pa}/{len(ra) - pa}, {b} {pb}/{len(rb) - pb} | "
                   f"{'-' if p is None else f'{p:.4f}'} | {len(pairs)} | {b_only} / {a_only} | {sign_test(b_only, a_only):.4f} |")
    return out


def per_task_section(latest, arms, tasks):
    names = sorted({t for (_, t, _) in latest if not tasks or t in tasks})
    out = ["## Passes per task", "", "| Task | " + " | ".join(arms) + " |", "| --- |" + " ---: |" * len(arms)]
    for task in names:
        cells = []
        for arm in arms:
            rs = [r for r in runs(latest, arm) if r["task"] == task]
            cells.append(f"{sum(bool(r['pass']) for r in rs)}/{len(rs)}")
        out.append(f"| {task} | " + " | ".join(cells) + " |")
    return out


def compaction_split(latest, arms, tasks):
    out = ["## Pass rate by compaction", "", "| Arm | compacted: passed / runs | not compacted: passed / runs |", "| --- | ---: | ---: |"]
    for arm in arms:
        rs = runs(latest, arm, tasks)
        yes = [r for r in rs if r.get("compactions")]
        no = [r for r in rs if not r.get("compactions")]
        out.append(f"| {arm} | {sum(bool(r['pass']) for r in yes)} / {len(yes)} | {sum(bool(r['pass']) for r in no)} / {len(no)} |")
    return out


def metric_section(latest, arms, tasks):
    out = ["## Metrics", "", "| Metric | " + " | ".join(f"{a} mean +- SD" for a in arms) + " | "
           + " | ".join(f"{b} - {a}: diff +- SD (p)" for a, b in itertools.combinations(arms, 2)) + " |",
           "| --- |" + " ---: |" * (len(arms) + math.comb(len(arms), 2))]
    for metric, label in METRICS:
        cells = []
        for arm in arms:
            mean, sd, _ = A.mean_sd([A.value(r, metric) for r in runs(latest, arm, tasks)])
            cells.append(A.pm(mean, sd))
        for a, b in itertools.combinations(arms, 2):
            keys = sorted({(t, r) for (arm, t, r) in latest if arm in (a, b) and (not tasks or t in tasks)})
            diffs = []
            for t, r in keys:
                x, y = latest.get((a, t, r)), latest.get((b, t, r))
                if x and y and A.value(x, metric) is not None and A.value(y, metric) is not None:
                    diffs.append(A.value(y, metric) - A.value(x, metric))
            mean, sd, n = A.mean_sd(diffs)
            p = A.permutation_p(diffs) if diffs else None
            cells.append("-" if not n else f"{A.pm(mean, sd)} ({p:.3f})")
        out.append(f"| {label} | " + " | ".join(cells) + " |")
    return out


def run_table(latest, arms, tasks):
    out = ["## Runs", "",
           "| Task | Rep | Arm | pass | failed parts | wall s | timed out | compactions (turn) | prompt before -> after first | "
           "peak prompt | errors after compaction | longest streak | notices |",
           "| --- | ---: | --- | --- | --- | ---: | --- | --- | ---: | ---: | ---: | ---: | ---: |"]
    for (arm, task, rep), r in sorted(latest.items(), key=lambda kv: (kv[0][1], kv[0][2], arms.index(kv[0][0]) if kv[0][0] in arms else 99)):
        if arm not in arms or (tasks and task not in tasks):
            continue
        events = r.get("compaction_events") or []
        first = events[0] if events else {}
        turns = ",".join(str(e.get("turn")) for e in events)
        failed = ",".join(k for k, v in (r.get("check") or {}).get("parts", {}).items() if not v.get("pass")) or "-"
        change = f"{first.get('prompt_tokens_before')} -> {first.get('prompt_tokens_after')}" if events else "-"
        out.append(f"| {task} | {rep} | {arm} | {'yes' if r['pass'] else 'NO'} | {failed} | {r.get('wall_s', 0):.0f} | "
                   f"{'yes' if r.get('timed_out') else '-'} | {r.get('compactions', 0)}{f' ({turns})' if events else ''} | {change} | "
                   f"{r.get('peak_prompt_tokens', 0)} | {r.get('post_compaction_tool_errors', 0)} | "
                   f"{r.get('max_consecutive_tool_errors', 0)} | {r.get('failure_notice_messages', 0)} |")
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--results", nargs="+", type=pathlib.Path, default=[HERE / "results" / "results.jsonl"])
    p.add_argument("--arms", nargs="+", required=True, help="arm labels; the first is the baseline of each comparison")
    p.add_argument("--tasks", nargs="*", help="restrict to these tasks")
    p.add_argument("--out", type=pathlib.Path)
    args = p.parse_args()
    latest = A.load(args.results)
    counts = ", ".join(f"{arm} {len(runs(latest, arm, args.tasks))}" for arm in args.arms)
    report = [f"# Live A/B: {' vs '.join(args.arms)}", "", f"Runs per arm: {counts}. The latest record of each (arm, task, rep) is used.", ""]
    for section in (pass_section, per_task_section, compaction_split, metric_section, run_table):
        report += section(latest, args.arms, args.tasks) + [""]
    text = "\n".join(report)
    print(text)
    if args.out:
        args.out.write_text(text + "\n")


if __name__ == "__main__":
    main()
