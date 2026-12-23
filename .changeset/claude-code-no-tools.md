---
roder-ext-claude-code: patch
roder: patch
---

# Claude Code gets no tools when a request offers none

A request without tools, such as `roder exec` with an empty allowlist, left Claude Code's own tools
(Bash, Read, Edit and the rest) switched on. They are now off, and so are the Claude-in-Chrome
browser tools. With `tool_choice: none`, MCP servers from your Roder config are not loaded either.
