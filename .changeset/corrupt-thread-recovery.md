---
roder-ext-jsonl-thread-store: patch
roder: patch
---

One damaged thread no longer stops Roder from starting. Its metadata is rebuilt when its workspace and tool limits are still readable, and the damaged file is kept beside it; otherwise only that thread stays closed.
