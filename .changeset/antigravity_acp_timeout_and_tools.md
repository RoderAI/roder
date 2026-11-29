---
roder: patch
roder-ext-antigravity-backend: patch
roder-app-server: patch
---

# Fix Antigravity ACP timeouts and missing tool details

- Long-running Antigravity turns no longer time out after 10 minutes. Cancellation still times out after 30 seconds, and startup and control requests have more time to finish.
- Completed tool calls show up even when Antigravity sends no separate start event. Restored history recovers tool inputs when Antigravity provides them in a later update.
- Added app-server regression coverage for restoring idle status and recording the failure after a backend disconnect.

Antigravity is available in builds with the `antigravity` feature, not the stock Base binary.
