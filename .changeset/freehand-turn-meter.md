---
roder-core: minor
roder-config: minor
roder: patch
---

# Add an opt-in per-round turn meter

`[context] meter = true` appends one descriptive status line (round, context fill against the effective window, thread input tokens with cached share, and turn time) to the last tool result of each tool round. The line lives only in the turn's in-memory transcript: it is never persisted, compaction strips it before summarising, and the request prefix stays byte-stable within the turn. It is off by default, so requests are unchanged when it is not enabled.
