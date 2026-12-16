---
roder: patch
roder-gpui: patch
roder-core: patch
roder-api: patch
roder-app-server: patch
roder-ext-claude-code: patch
roder-ext-anthropic: patch
---

Keep the active prompt and matched tool calls across local context compaction and restart. Cover the entire older history when summarizing, including when the summary request exceeds the model window.
