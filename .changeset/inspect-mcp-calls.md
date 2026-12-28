---
roder: patch
roder-api: patch
roder-core: patch
roder-app-server: patch
roder-ext-claude-code: patch
roder-ext-subagents: patch
roder-tui: patch
---

# Inspect MCP calls in the terminal

Click an MCP call, or select it and press Enter, to see its arguments and result. Calls that Claude Code runs itself, such as Claude in Chrome, now report their real output and errors. They stay marked as running until the result arrives, and calls without arguments no longer look stuck.
