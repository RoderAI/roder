---
roder: patch
roder-ext-claude-code: patch
---

# Keep Claude Code warnings off the screen

Messages that the `claude` CLI prints, such as `[claude-code:unrecognized_model]`, no longer appear on
top of the status line. If Claude Code crashes, the error in the conversation now includes the last
thing it printed.
