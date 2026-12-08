---
roder: patch
roder-core: patch
---

# Remove 1,024 tool-round ceiling, guard eval verification gate, and make `roder exec --json` streaming O(N)

- Allow turns in `roder-core` to continue without an upper round limit while tool calls succeed unless `reliability.max_model_calls_per_turn` or a turn deadline is explicitly configured.
- Skip `VerificationGateState` completion blocking when `verification_review` is absent from the active tool catalog so narrow `[tools].allowlist` configurations cannot deadlock eval turns.
- Emit incremental `delta` (omitting cumulative `text`) on `item.updated` events in `roder exec --json` and evict per-item buffers on `item/started` and `item/completed`, fixing O(N^2) JSONL log bloat and cross-round message concatenation on reused item IDs.
