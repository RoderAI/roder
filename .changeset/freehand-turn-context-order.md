---
roder-core: patch
---

# Keep per-turn context out of the cached history prefix

Prompt-dependent context blocks (entry-point hints, invoked skill bodies, memory, knowledge and retrieved documents) now sit after prior history, right before the current user message. Stable blocks (the skill index, repository facts and prior summaries) still lead the request. A new turn therefore no longer changes the request ahead of the whole thread history, so providers can reuse their prompt cache for it.
