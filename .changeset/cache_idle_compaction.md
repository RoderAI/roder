---
roder: patch
roder-core: minor
roder-api: minor
roder-extension-host: patch
roder-ext-anthropic: minor
roder-ext-bedrock: minor
roder-ext-openai-responses: minor
---

# Compact idle conversations before their prompt cache expires

Roder schedules one background compaction when the last request used more than 35% of the model's context window and the provider supplies a cache lifetime. Resuming work cancels the pending timer.
