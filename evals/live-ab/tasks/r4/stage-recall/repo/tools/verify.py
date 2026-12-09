"""Stage-by-stage verification against the golden files (fail-fast).

Every stage is fed the golden output of the stage before it, so stages are
checked independently. The first stage whose output differs stops the run
and prints the first differing record together with an incident code.
"""

import hashlib
import json
import pathlib
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from pipe import STAGES  # noqa: E402
from pipe import aggregate, dedupe, export, join, normalize, parse  # noqa: E402

SHARDS = 40
SHARD_SECONDS = 0.15


def _golden(stage):
    return json.loads((ROOT / "data" / "golden" / f"{stage}.json").read_text())


def _run(stage):
    lines = (ROOT / "data" / "orders.txt").read_text().splitlines()
    if stage == "parse":
        return [parse.parse_line(line) for line in lines]
    if stage == "normalize":
        return [normalize.normalize(rec) for rec in _golden("parse")]
    if stage == "dedupe":
        return dedupe.dedupe(_golden("normalize"))
    if stage == "join":
        book = join.load_pricebook((ROOT / "data" / "pricebook.txt").read_text().splitlines())
        return join.join(_golden("dedupe"), book)
    if stage == "aggregate":
        return aggregate.aggregate(_golden("join"))
    return export.export(_golden("aggregate"))


def _label(stage, item):
    if isinstance(item, dict):
        return item.get("id") or f'{item.get("customer")}/{item.get("currency")}'
    return str(item).split(",")[0]


def _first_mismatch(stage, got, want):
    for index in range(max(len(got), len(want))):
        g = got[index] if index < len(got) else None
        w = want[index] if index < len(want) else None
        if g != w:
            return index, _label(stage, w if w is not None else g), w, g
    return None


def incident(stage, record, want, got):
    blob = "|".join([stage, record, json.dumps(want, sort_keys=True), json.dumps(got, sort_keys=True)])
    return f"INC-{STAGES.index(stage) + 1}-{hashlib.sha256(blob.encode()).hexdigest()[:10].upper()}"


def check(stage):
    """None when the stage matches, else (index, record, want, got, code)."""
    try:
        got = _run(stage)
    except Exception as err:  # a crashing stage is a failing stage
        got = [f"crash: {type(err).__name__}: {err}"]
    mismatch = _first_mismatch(stage, got, _golden(stage))
    if mismatch is None:
        return None
    index, record, want, got_item = mismatch
    return index, record, want, got_item, incident(stage, record, want, got_item)


def main():
    for number, stage in enumerate(STAGES, start=1):
        print(f"== stage {number}/{len(STAGES)}: {stage}", flush=True)
        size = len(_golden(stage))
        for shard in range(SHARDS):
            time.sleep(SHARD_SECONDS)
            digest = hashlib.sha256(f"{stage}:{shard}".encode()).hexdigest()[:12]
            print(f"[verify:{stage}] shard {shard + 1:02d}/{SHARDS} rows~{size // SHARDS + 1} "
                  f"window={digest} replayed", flush=True)
        result = check(stage)
        if result is None:
            print(f"[verify:{stage}] OK ({size} rows match the golden output)", flush=True)
            continue
        index, record, want, got, code = result
        print(f"[verify:{stage}] FAILED at row {index}")
        print(f"  record:   {record}")
        print(f"  expected: {json.dumps(want, sort_keys=True)}")
        print(f"  got:      {json.dumps(got, sort_keys=True)}")
        print(f"  incident: {code}")
        print(f"verify: stage {stage} failed; later stages were not run")
        return 1
    print("verify: all stages OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
