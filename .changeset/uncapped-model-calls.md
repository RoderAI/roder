---
roder-core: patch
roder: patch
---

Long-running turns no longer stop after 512 model calls by default. Set `reliability.max_model_calls_per_turn` to opt into a ceiling. Tool failure limits are unchanged.
