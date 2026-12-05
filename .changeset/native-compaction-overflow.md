---
roder-core: patch
roder-ext-openai-responses: patch
roder: patch
---

# Recover native compaction from oversized tool history

Retry rejected OpenAI and Codex compaction with smaller tool outputs without
rewriting the stored transcript. Long turns can compact again when they refill
the context window.
