# settle

Replays a day of payment events, converts every amount to USD with the
day's rate tables, aggregates per shard and reconciles the totals against
the bank statement in `data/statement.json`.

    ./replay.sh            # INFO and above on stdout, DEBUG in logs/replay.log
    ./replay.sh --quiet    # summary only

Inputs (all under `data/`, owned by the upstream export job, never edited by
hand):

- `events.jsonl`: one event per line. Event ids are unique within a shard;
  upstream retransmits some events, and a retransmission repeats the shard,
  id and payload exactly.
- `rates/<CUR>.v2.json`: today's rate table (USD per unit), with
  `rates/manifest.json` holding the sha256 of each v2 file's bytes as exported.
  `rates/<CUR>.v1.json` is yesterday's table, used only as a fallback.
- `statement.json`: the bank's per-shard USD totals.

Amounts are converted per event and rounded half-up to cents.
