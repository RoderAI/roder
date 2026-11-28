## 0.1.2 (2026-11-28)

### Fixes

#### Fix Claude Code prompts stalling on composer suggestions

Disable prompt suggestions only in Roder-managed Claude Code sessions so
placeholder text does not block new turns. Standalone Claude Code settings are
unchanged.

## 0.1.1 (2026-11-28)

### Features

#### Run interactive Claude Code in the Roder conversation UI

Roder owns a hidden PTY and renders Claude Code's assistant text, tools,
permission requests, and supported questions in its ordinary chat UI.
Desktop clients use the same structured app-server conversation protocol.

Display Claude’s live working caption and token usage in Roder, and open its
native workflow and background subagent menus from slash commands.
