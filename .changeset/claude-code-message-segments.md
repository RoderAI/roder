---
roder-ext-claude-code: patch
roder-core: patch
roder-app-server: patch
roder: patch
---

# Keep Claude Code narration separate from tool calls

Claude Code turns now save each text block as its own assistant message, in
order between the turn's tool calls. Previously every narration line was merged
into one final message after all tool calls, so clients showed one run-on
paragraph. Text that streams after a completed message now opens a new item in
live updates and in saved history.
