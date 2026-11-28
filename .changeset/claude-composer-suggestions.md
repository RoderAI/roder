---
roder-ext-claude-code-backend: patch
roder: patch
---

# Fix Claude Code prompts stalling on composer suggestions

Disable prompt suggestions only in Roder-managed Claude Code sessions so
placeholder text does not block new turns. Standalone Claude Code settings are
unchanged.
