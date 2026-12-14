"""Summarize storage.rs CSV. Prices are illustrative, not a cloud invoice."""

import argparse
import csv
import math
import statistics
import sys
from collections import defaultdict


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pg", type=float, default=0.115, help="USD/GiB-month")
    parser.add_argument("--s3", type=float, default=0.023, help="USD/GiB-month")
    parser.add_argument("--put", type=float, default=0.005, help="USD/1k PUTs")
    parser.add_argument("--get", type=float, default=0.0004, help="USD/1k GETs")
    parser.add_argument("--months", type=float, default=1)
    args = parser.parse_args()
    if any(not math.isfinite(v) or v < 0 for v in vars(args).values()):
        parser.error("prices and months must be finite and nonnegative")
    groups = defaultdict(dict)
    for row in csv.DictReader(sys.stdin):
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
