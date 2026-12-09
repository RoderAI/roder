"""Replays data/events.jsonl. Usage: python3 -m settle.replay [--quiet]"""

import json
import pathlib
import random
import sys

from settle.convert import signed, to_usd
from settle.dedupe import Deduper
from settle.ledger import Ledger
from settle.log import Log
from settle.rates import RateBook
from settle.reconcile import load_statement, reconcile

ROOT = pathlib.Path(__file__).resolve().parent.parent
BATCH = 5


def clock_of(event):
    return event["ts"][11:19]


def load_events(path):
    with open(path, encoding="utf-8") as fh:
        return [json.loads(line) for line in fh if line.strip()]


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    log = Log(ROOT / "logs" / "replay.log", quiet="--quiet" in argv)
    noise = random.Random(7)  # simulated upstream timings, deterministic
    events = load_events(ROOT / "data" / "events.jsonl")
    rates = RateBook(ROOT / "data" / "rates", log)
    dedupe = Deduper(log)
    ledger = Ledger()
    log.info(events[0]["ts"][11:19], f"replay: {len(events)} events from data/events.jsonl")
    for start in range(0, len(events), BATCH):
        batch = events[start:start + BATCH]
        clock = clock_of(batch[0])
        posted = 0
        for event in batch:
            log.debug(clock_of(event), f"event {event['id']} shard={event['shard']:02d} {event['kind']} "
                                        f"{event['amount']} {event['cur']}")
            if not dedupe.accept(event, clock_of(event)):
                continue
            usd = to_usd(signed(event), rates.rate(event["cur"], clock_of(event)))
            ledger.post(event["shard"], usd)
            posted += 1
        latency = int(noise.lognormvariate(3.0, 0.6))
        log.info(clock, f"batch {start // BATCH + 1:05d}: {posted}/{len(batch)} posted, upstream ack {latency}ms")
        roll = noise.random()
        if roll < 0.012:
            log.warn(clock, f"upstream: slow ack {latency * 40}ms for batch {start // BATCH + 1:05d} (retrying ack only)")
        elif roll < 0.02:
            log.warn(clock, f"fx: quote for {batch[0]['cur']} is {noise.randint(20, 30)}h old; within 36h tolerance")
        elif roll < 0.024:
            log.warn(clock, "store: fsync took longer than 250ms")
        if (start // BATCH + 1) % 400 == 0:
            log.info(clock, f"progress: {start + len(batch)}/{len(events)} events, {dedupe.dropped} duplicates dropped")
    clock = events[-1]["ts"][11:19]
    log.info(clock, f"replay: done, {dedupe.dropped} duplicates dropped, {sum(ledger.counts.values())} events posted")
    failed = reconcile(ledger, load_statement(ROOT / "data" / "statement.json"), log, clock)
    if failed:
        log.error(clock, f"RESULT: {len(failed)} of {len(load_statement(ROOT / 'data' / 'statement.json'))} shards "
                         f"failed reconciliation: {', '.join(f'{s:02d}' for s in failed)}")
    else:
        log.info(clock, "RESULT: all shards reconciled")
    log.close()
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
