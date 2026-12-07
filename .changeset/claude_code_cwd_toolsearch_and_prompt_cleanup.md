---
roder-api: minor
roder-core: patch
roder-context: patch
roder-ext-claude-code: patch
roder: patch
---

# Propagate per-thread workspace cwd and enable ToolSearch in Claude Code provider

Pass the active thread workspace directory through `RuntimeHints` so `roder-ext-claude-code` loads project `CLAUDE.md` and `.claude/rules` from the thread's repository, enable Claude Code `ToolSearch` so MCP tool schemas load on demand instead of eagerly on every turn, render clean transcript text instead of Rust `Debug` structs, and require prompt or workspace signal before suggesting entrypoint files.
