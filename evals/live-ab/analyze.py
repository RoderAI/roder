"""Paired analysis of live A/B results.

    python3 -I evals/live-ab/analyze.py --baseline base --treatment new \
        [--results evals/live-ab/results/results.jsonl] [--out report.md]

Pairs runs by (task, rep). If a (arm, task, rep) was run more than once, the
latest record wins. Dry runs are ignored. For each metric it reports per-arm
mean +- SD, the mean paired difference (treatment - baseline) with its SD, and
a two-sided paired permutation (sign-flip) p-value: exact when there are at
most 16 pairs, otherwise 10,000 random sign flips with a fixed seed.
"""

import argparse
import itertools
import json
import math
import pathlib
import random
import statistics

HERE = pathlib.Path(__file__).resolve().parent

METRICS = [
    ("pass", "pass rate"),
    ("wall_s", "wall time (s)"),
    ("model_calls", "model calls"),
    ("tool_calls", "tool calls"),
    ("input_tokens", "input tokens"),
    ("cached_input_tokens", "cached input tokens"),
    ("uncached_input_tokens", "uncached input tokens"),
    ("cache_share", "cached share of input"),
    ("output_tokens", "output tokens"),
    ("peak_prompt_tokens", "peak prompt tokens"),
    ("poll_calls", "empty-input polls"),
    ("write_stdin_calls", "write_stdin calls"),
    ("results_still_running", "results still running"),
    ("tool_result_chars_total", "tool result chars"),
    ("compactions", "compactions"),
    ("tool_errors", "tool results with is_error"),
    ("failure_continuations", "failure-streak continuations"),
    ("failure_notice_messages", "failure notices / continuation prompts"),
]
EXACT_MAX_PAIRS = 16
RESAMPLES = 10_000
SEED = 20261207


def load(paths):
    latest = {}
    for path in paths:
        for line in pathlib.Path(path).read_text().splitlines():
            if not line.strip():
                continue
            rec = json.loads(line)
            if rec.get("dry_run"):
                continue
            key = (rec["arm"], rec["task"], rec["rep"])
            if key not in latest or rec["started_at"] >= latest[key]["started_at"]:
                latest[key] = rec
    return latest


def value(rec, metric):
    if metric == "turn2_first_call_cache_share":
        turns = rec.get("per_turn") or []
        return turns[1]["first_call_cache_share"] if len(turns) > 1 else None
    v = rec.get(metric)
    if isinstance(v, bool):
        return 1.0 if v else 0.0
    return v


def mean_sd(xs):
    xs = [x for x in xs if x is not None]
    if not xs:
        return None, None, 0
    sd = statistics.stdev(xs) if len(xs) > 1 else 0.0
    return statistics.fmean(xs), sd, len(xs)


def permutation_p(diffs):
    """Two-sided paired sign-flip test on the mean difference."""
    n = len(diffs)
    if n == 0:
        return None
    observed = abs(sum(diffs))
    tol = 1e-9 * max(1.0, observed)
    if all(d == 0 for d in diffs):
        return 1.0
    if n <= EXACT_MAX_PAIRS:
        hits = total = 0
        for signs in itertools.product((1, -1), repeat=n):
            total += 1
            hits += abs(sum(s * d for s, d in zip(signs, diffs))) >= observed - tol
        return hits / total
    rng = random.Random(SEED)
    hits = sum(
        abs(sum(d if rng.random() < 0.5 else -d for d in diffs)) >= observed - tol
        for _ in range(RESAMPLES)
    )
    return (hits + 1) / (RESAMPLES + 1)


def fmt(x, digits=1):
    if x is None:
        return "-"
    if isinstance(x, float) and (abs(x) < 10 and x != int(x)):
        return f"{x:.3f}"
    if abs(x) >= 1000:
        return f"{x:,.0f}"
    return f"{x:.{digits}f}"


def pm(mean, sd):
    return "-" if mean is None else f"{fmt(mean)} +- {fmt(sd)}"


def analyze(latest, baseline, treatment, tasks=None):
    keys = sorted({(t, r) for (a, t, r) in latest if a in (baseline, treatment)})
    if tasks:
        keys = [k for k in keys if k[0] in tasks]
    pairs = [(latest.get((baseline, t, r)), latest.get((treatment, t, r))) for t, r in keys]
    paired = [(a, b) for a, b in pairs if a and b]
    metrics = METRICS + [("turn2_first_call_cache_share", "turn-2 first-call cached share")]
    rows = []
    for metric, label in metrics:
        a_vals = [value(rec, metric) for (arm, _, _), rec in latest.items() if arm == baseline and (not tasks or rec["task"] in tasks)]
        b_vals = [value(rec, metric) for (arm, _, _), rec in latest.items() if arm == treatment and (not tasks or rec["task"] in tasks)]
        diffs = [value(b, metric) - value(a, metric) for a, b in paired
                 if value(a, metric) is not None and value(b, metric) is not None]
        am, asd, an = mean_sd(a_vals)
        bm, bsd, bn = mean_sd(b_vals)
        dm, dsd, dn = mean_sd(diffs)
        rel = (bm - am) / am * 100 if am not in (None, 0) and bm is not None else None
        rows.append({
            "metric": metric, "label": label,
            "baseline": (am, asd, an), "treatment": (bm, bsd, bn),
            "diff": (dm, dsd, dn), "rel_pct": rel, "p": permutation_p(diffs) if diffs else None,
        })
    return rows, len(paired), len(keys)


def table(rows, baseline, treatment):
    out = [
        f"| Metric | {baseline} mean +- SD (n) | {treatment} mean +- SD (n) | paired diff +- SD (pairs) | change | p |",
        "| --- | ---: | ---: | ---: | ---: | ---: |",
    ]
    for r in rows:
        if r["baseline"][2] == 0 and r["treatment"][2] == 0:
            continue
        a, b, d = r["baseline"], r["treatment"], r["diff"]
        rel = "-" if r["rel_pct"] is None else f"{r['rel_pct']:+.1f}%"
        p = "-" if r["p"] is None else f"{r['p']:.4f}"
        out.append(f"| {r['label']} | {pm(a[0], a[1])} ({a[2]}) | {pm(b[0], b[1])} ({b[2]}) | "
                   f"{pm(d[0], d[1])} ({d[2]}) | {rel} | {p} |")
    return "\n".join(out)


def per_task_table(latest, baseline, treatment, metrics=("pass", "input_tokens", "uncached_input_tokens", "model_calls", "wall_s")):
    tasks = sorted({t for (_, t, _) in latest})
    head = "| Task | " + " | ".join(f"{m} {baseline} / {treatment}" for m in metrics) + " |"
    out = [head, "| --- |" + " ---: |" * len(metrics)]
    for task in tasks:
        cells = []
        for m in metrics:
            a = mean_sd([value(r, m) for (arm, t, _), r in latest.items() if arm == baseline and t == task])[0]
            b = mean_sd([value(r, m) for (arm, t, _), r in latest.items() if arm == treatment and t == task])[0]
            cells.append(f"{fmt(a)} / {fmt(b)}")
        out.append(f"| {task} | " + " | ".join(cells) + " |")
    return "\n".join(out)


def tool_mix(latest, arm):
    total = {}
    runs = 0
    for (a, _, _), rec in latest.items():
        if a != arm:
            continue
        runs += 1
        for name, count in (rec.get("tool_calls_by_name") or {}).items():
            total[name] = total.get(name, 0) + count
    return ", ".join(f"{k} {v / runs:.1f}" for k, v in sorted(total.items(), key=lambda kv: -kv[1])) if runs else "-"


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--results", nargs="+", type=pathlib.Path, default=[HERE / "results" / "results.jsonl"])
    p.add_argument("--baseline", required=True)
    p.add_argument("--treatment", required=True)
    p.add_argument("--tasks", nargs="*", help="restrict to these tasks")
    p.add_argument("--out", type=pathlib.Path, help="also write the markdown report here")
    p.add_argument("--json", type=pathlib.Path, help="also write the rows as JSON here")
    args = p.parse_args()

    latest = load(args.results)
    rows, npairs, nkeys = analyze(latest, args.baseline, args.treatment, args.tasks)
    errors = [f"{a}/{t}/rep{r}" for (a, t, r), rec in sorted(latest.items())
              if a in (args.baseline, args.treatment) and (rec.get("timed_out") or rec.get("exec_failed"))]
    report = [
        f"# Live A/B: {args.treatment} vs {args.baseline}",
        "",
        f"{npairs} complete pairs of {nkeys} (task, rep) keys. p: two-sided paired sign-flip permutation test "
        f"({'exact' if npairs <= EXACT_MAX_PAIRS else f'{RESAMPLES} resamples, seed {SEED}'}). "
        "Change is relative to the baseline mean.",
        "",
        table(rows, args.baseline, args.treatment),
        "",
        "## Per task (means)",
        "",
        per_task_table(latest, args.baseline, args.treatment),
        "",
        "## Tool calls per run",
        "",
        f"- {args.baseline}: {tool_mix(latest, args.baseline)}",
        f"- {args.treatment}: {tool_mix(latest, args.treatment)}",
        "",
        f"Runs that timed out or whose exec failed: {', '.join(errors) if errors else 'none'}",
    ]
    text = "\n".join(report)
    print(text)
    if args.out:
        args.out.write_text(text + "\n")
    if args.json:
        args.json.write_text(json.dumps(rows, indent=1, default=lambda x: None if isinstance(x, float) and math.isnan(x) else x))


if __name__ == "__main__":
    main()
