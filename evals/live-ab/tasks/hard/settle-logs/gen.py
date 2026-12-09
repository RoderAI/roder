"""Generates the settle-logs fixture data (deterministic): data/events.jsonl,
data/rates/*, data/statement.json. The statement is computed here with the
correct rules (dedupe on (shard, id), today's v2 rates), independently of the
fixture's settle package."""

import hashlib
import json
import random
from decimal import ROUND_HALF_UP, Decimal

N_EVENTS = 24_000
SHARDS = list(range(1, 17))
JPY_SHARDS = (7, 11)
CROSS_SHARD_TARGETS = (4, 12)  # shards whose events reuse an id first seen in another shard
RATES = {  # currency: (v1, v2) USD per unit
    "USD": ("1", "1"),
    "EUR": ("1.0841", "1.0857"),
    "GBP": ("1.2702", "1.2688"),
    "CHF": ("1.1312", "1.1329"),
    "CAD": ("0.7391", "0.7384"),
    "AUD": ("0.6602", "0.6611"),
    "SEK": ("0.0957", "0.0959"),
    "JPY": ("0.006698", "0.006731"),
}
CENT = Decimal("0.01")


def _table(cur, version, rate, crlf=False):
    text = json.dumps({"currency": cur, "version": version, "usd_per_unit": rate,
                       "source": "treasury-export", "published": "2026-06-30"}, indent=2) + "\n"
    return text.replace("\n", "\r\n") if crlf else text


def generate(dest):
    rng = random.Random(20261208)
    data = dest / "data"
    rates_dir = data / "rates"
    rates_dir.mkdir(parents=True)
    manifest = {}
    for cur, (v1, v2) in RATES.items():
        (rates_dir / f"{cur}.v1.json").write_bytes(_table(cur, "v1", v1).encode())
        # The JPY table comes from a different exporter that writes CRLF.
        raw = _table(cur, "v2", v2, crlf=(cur == "JPY")).encode()
        (rates_dir / f"{cur}.v2.json").write_bytes(raw)
        manifest[f"{cur}.v2.json"] = hashlib.sha256(raw).hexdigest()
    (rates_dir / "manifest.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")

    used = {s: set() for s in SHARDS}
    events = []
    for index in range(N_EVENTS):
        seconds = int(index * 86_000 / N_EVENTS) + rng.randint(0, 3)
        shard = rng.choice(SHARDS)
        frac = index / N_EVENTS
        if shard in JPY_SHARDS and frac > 0.47 and rng.random() < 0.5:
            cur = "JPY"
            amount = Decimal(rng.randint(500, 250_000))
        else:
            cur = rng.choice(["USD", "USD", "USD", "EUR", "EUR", "GBP", "CHF", "CAD", "AUD", "SEK"])
            amount = Decimal(rng.randint(100, 250_000)) / 100
        while True:
            eid = f"E{rng.randint(1, 10**8):08d}"
            if all(eid not in ids for ids in used.values()):
                break
        used[shard].add(eid)
        events.append({
            "id": eid, "shard": shard,
            "ts": f"2026-06-30T{seconds // 3600:02d}:{seconds % 3600 // 60:02d}:{seconds % 60:02d}Z",
            "cur": cur, "amount": f"{amount:.2f}",
            "kind": "refund" if rng.random() < 0.08 else "charge",
        })
    # Five events in shards 4 and 12 legitimately reuse an id that another
    # shard used earlier (ids are only unique within a shard).
    for k, pos in enumerate((8_400, 10_100, 11_800, 13_350, 15_200)):
        target = CROSS_SHARD_TARGETS[k % 2]
        donor = next(e for e in events[pos - 4000:pos] if e["shard"] != target)
        event = events[pos]
        used[event["shard"]].discard(event["id"])
        event["shard"] = target
        event["id"] = donor["id"]
        used[target].add(donor["id"])
    # Retransmissions: exact copies shortly after the original.
    for pos in sorted(rng.sample(range(200, N_EVENTS - 200), 40), reverse=True):
        events.insert(pos + rng.randint(3, 40), dict(events[pos]))

    with open(data / "events.jsonl", "w") as fh:
        for event in events:
            fh.write(json.dumps(event, separators=(",", ":")) + "\n")

    totals = {s: Decimal("0.00") for s in SHARDS}
    seen = set()
    for event in events:
        key = (event["shard"], event["id"])
        if key in seen:
            continue
        seen.add(key)
        amount = Decimal(event["amount"])
        if event["kind"] == "refund":
            amount = -amount
        rate = Decimal(RATES[event["cur"]][1])
        totals[event["shard"]] += (amount * rate).quantize(CENT, rounding=ROUND_HALF_UP)
    statement = {"date": "2026-06-30", "currency": "USD",
                 "shards": {f"{s:02d}": f"{totals[s]:.2f}" for s in SHARDS}}
    (data / "statement.json").write_text(json.dumps(statement, indent=2) + "\n")
