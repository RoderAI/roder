---
roder: minor
roder-gpui: patch
roder-tui: minor
roder-api: minor
roder-core: minor
roder-config: patch
roder-app-server: minor
roder-ext-claude-code: minor
roder-ext-claude-code-backend: minor
---

# Use a 500K context window for Claude models

Claude models on Anthropic and Claude Code now work to a 500,000-token context window, the same as
GPT and Codex models. Before, Roder showed 1M, while Claude Code compacted at its own limit.

The setting in Settings > Context window now covers Claude too. Set it to 1000000 to use the full
window.
