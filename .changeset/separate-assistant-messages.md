---
roder: patch
roder-tui: patch
---

# Keep separate assistant messages apart while streaming

Two assistant messages in a row no longer run together as one sentence in the live transcript. This
mostly showed up with Claude Code, when it looked up tools between the two messages.
