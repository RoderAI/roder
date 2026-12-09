---
roder-api: minor
roder-core: minor
roder-ext-openai-responses: minor
roder: patch
roder-extension-host: patch
roder-ext-anthropic: patch
roder-ext-gemini: patch
roder-ext-vertex: patch
roder-ext-cursor: patch
roder-ext-claude-code: patch
---

# Custom providers' context windows reach the runtime, and tool guidance uses wire names

- A custom provider's configured `context_window` now reaches the runtime whatever its protocol. Before, only Chat Completions providers passed it on, so a custom Responses provider got no compaction threshold and the `[context] meter` line showed `ctx 9K` with no window. `RuntimeConfig::custom_provider_context_windows` holds the windows. `roder_core::effective_context_window` is the one place that resolves the window. `model_context_budgets` now gives custom providers a window and a compaction threshold: 90% of the window by default, and an explicit `auto_compact_token_limit` still wins but is capped at the window. Custom Responses engines also report the configured window in their model metadata (`OpenAiResponsesEngine::with_context_window`).
- Tool guidance now names tools the way the model sees them. `InferenceEngine::tool_wire_name` gives that name: by default the function-tool convention (`discovery.list` becomes `discovery_list`), `discovery__list` for Anthropic, `mcp__roder__Edit` for Claude Code, and the name unchanged for Gemini, Vertex and Cursor. `apply_tool_guidance` takes the engine's naming function and names only the discovery and file-editing tools on the request, so it no longer mentions `discovery.list` or Claude Code's `Edit`/`MultiEdit`/`Write` when the model cannot call them by those names.
