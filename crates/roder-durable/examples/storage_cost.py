"""Summarize storage.rs CSV. Prices are illustrative, not a cloud invoice."""

import argparse
import csv
import math
import statistics
import sys
from collections import defaultdict


def archives(reader, args, parser):
    groups = defaultdict(dict)
    for row in reader:
        fixture, size = row.pop("fixture"), int(row.pop("kib"))
        codec, trial = row.pop("codec"), int(row.pop("trial"))
        trials = groups[fixture, size, codec]
        if codec not in ("raw", "z1", "z3") or trial in trials:
            parser.error("invalid archive codec or duplicate trial")
        trials[trial] = {k: int(v) for k, v in row.items()}
    if not groups:
        parser.error("empty CSV")
    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow("fixture kib codec n bytes saved_pct write_cpu_ms fetch_cpu_ms "
                 "write_p50_ms fetch_p50_ms pg_usd_per_million archive_usd_per_million".split())
    for fixture, size in sorted({(k[0], k[1]) for k in groups}):
        samples = [groups[fixture, size, c] for c in ("raw", "z1", "z3")]
        if not all(s.keys() == samples[0].keys() for s in samples):
            parser.error(f"unpaired archives: {fixture} {size}")
        raw = statistics.mean(r["uploaded"] for r in samples[0].values())
        for codec, trials in zip(("raw", "z1", "z3"), samples):
            rows = list(trials.values())
            avg = {k: statistics.mean(r[k] for r in rows) for k in rows[0]}
            pg = avg["inline_bytes"] * args.pg * args.months / 2**30
            stored = avg["remaining_bytes"] * args.pg + avg["uploaded"] * args.s3
            requests = avg["puts"] * args.put + avg["gets"] * args.get * args.fetches
            cost = stored * args.months / 2**30 + requests / 1000
            out.writerow([
                fixture, size, codec, len(rows), round(avg["uploaded"]),
                round(100 * (1 - avg["uploaded"] / raw), 2),
                *[round(avg[k + "_cpu_us"] / 1000, 3) for k in ("archive", "fetch")],
                *[round(statistics.median(r[k + "_wall_us"] for r in rows) / 1000, 3)
                  for k in ("archive", "fetch")],
                round(pg * 1e6, 2), round(cost * 1e6, 2),
            ])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pg", type=float, default=0.115, help="USD/GiB-month")
    parser.add_argument("--s3", type=float, default=0.023, help="USD/GiB-month")
    parser.add_argument("--put", type=float, default=0.005, help="USD/1k PUTs")
    parser.add_argument("--get", type=float, default=0.0004, help="USD/1k GETs")
    parser.add_argument("--months", type=float, default=1)
    parser.add_argument("--fetches", type=float, default=1, help="lifetime fetches per archive")
    args = parser.parse_args()
    if any(not math.isfinite(v) or v < 0 for v in vars(args).values()):
        parser.error("prices and months must be finite and nonnegative")
    reader = csv.DictReader(sys.stdin)
    if "codec" in (reader.fieldnames or []):
        return archives(reader, args, parser)
    groups = defaultdict(dict)
    for row in reader:
        backend = row.pop("backend")
        key = int(row.pop("kib")), backend
        trial = int(row.pop("trial"))
        if backend not in ("pg", "s3") or trial in groups[key]:
            parser.error("invalid backend or duplicate trial")
        groups[key][trial] = {k: int(v) for k, v in row.items()}
    if not groups:
        parser.error("empty CSV")
    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow("kib backend n p50_ms p95_ms cpu_ms wall_ms kernel_us pg_bytes "
                 "uploaded downloaded gets puts usd_per_million break_even_months".split())
    for size in sorted({k for k, _ in groups}):
        if groups[size, "pg"].keys() != groups[size, "s3"].keys():
            parser.error(f"unpaired trials at {size} KiB")
        for backend in ("pg", "s3"):
            rows = list(groups[size, backend].values())
            latency = sorted(r["resume_us"] for r in rows)
            avg = {k: statistics.mean(r[k] for r in rows) for k in rows[0]}
            # Include all uploads as retained bytes (no dedup or GC savings).
            monthly = (avg["pg_bytes"] * args.pg + avg["uploaded"] * args.s3) / 2**30
            requests = (avg["puts"] * args.put + avg["gets"] * args.get) / 1000
            cost = (monthly * args.months + requests) * 1e6
            crossover = "-"
            if backend == "pg":
                inline = monthly
            elif inline > monthly:
                crossover = round(requests / (inline - monthly), 2)
            out.writerow([
                size, backend, len(rows), statistics.median(latency) / 1000,
                latency[math.ceil(len(rows) * 0.95) - 1] / 1000,
                *[round(avg[k] / 1000, 3) for k in ("cpu_us", "wall_us", "kernel_ns")],
                *[round(avg[k], 2) for k in ("pg_bytes", "uploaded", "downloaded", "gets", "puts")],
                round(cost, 2), crossover,
            ])


if __name__ == "__main__":
    main()
