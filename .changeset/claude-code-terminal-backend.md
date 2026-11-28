---
roder: minor
roder-api: major
roder-app-server: minor
roder-ext-antigravity-backend: patch
roder-ext-claude-code-backend: minor
roder-ext-codex-backend: patch
roder-protocol: minor
roder-tui: minor
roder-sdk-python: minor
roder-sdk-typescript: minor
---

# Run interactive Claude Code in the Roder conversation UI

Roder owns a hidden PTY and renders Claude Code's assistant text, tools,
permission requests, and supported questions in its ordinary chat UI.
Desktop clients use the same structured app-server conversation protocol.

Display Claude’s live working caption and token usage in Roder, and open its
native workflow and background subagent menus from slash commands.
