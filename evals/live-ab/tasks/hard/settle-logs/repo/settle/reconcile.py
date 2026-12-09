"""Compares computed per-shard totals with the bank statement."""

import json
from decimal import Decimal


def load_statement(path):
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh)
    return {int(shard): Decimal(total) for shard, total in doc["shards"].items()}


def reconcile(ledger, statement, log, clock):
    failed = []
    for shard in sorted(statement):
        computed = ledger.totals.get(shard, Decimal("0.00"))
        expected = statement[shard]
        if computed == expected:
            log.info(clock, f"reconcile: shard {shard:02d} ok {computed:,} USD ({ledger.counts.get(shard, 0)} events)")
        else:
            failed.append(shard)
            log.error(
                clock,
                f"reconcile: shard {shard:02d} MISMATCH computed {computed:,} USD expected {expected:,} USD "
                f"(diff {computed - expected:+,})",
            )
    return failed
