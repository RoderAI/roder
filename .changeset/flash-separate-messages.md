---
roder-gpui: patch
---

# Keep separate assistant messages apart in Flash

Two assistant messages in a row no longer run together as one sentence while a reply is streaming. This
mostly showed up with Claude Code, when it looked up tools between the two messages.
