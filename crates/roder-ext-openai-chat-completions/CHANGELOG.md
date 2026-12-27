## 0.5.4 (2026-12-27)

### Fixes

#### Add DeepSeek to the released CLI, with its current models

- The released `roder` now includes DeepSeek. Before, only custom builds had it. Set `DEEPSEEK_API_KEY` to
  use it.
- DeepSeek now offers `deepseek-flash` (V4.1 Flash, the new default) and `deepseek-v4-pro`, both with their
  full 1M-token context instead of 128K. The old names `deepseek-chat`, `deepseek-reasoner` and
  `deepseek-v4-flash` all ran the same Flash model and are no longer listed.
- `deepseek-flash` can see images, including screenshots from tools. Images sent to `deepseek-v4-pro`, which
  cannot see them, are replaced with a note so that it does not guess.
- Turns with thinking on no longer fail when DeepSeek calls a tool without thinking first.
- Token usage now counts reasoning tokens for DeepSeek and other Chat Completions providers.
- `roder exec --image` sends the image. Before, it was dropped without an error for every provider.
- `roder exec --json` reports `reasoning_output_tokens` instead of always 0.

## 0.5.3 (2026-12-27)

### Fixes

#### Move to roder-config and roder-core 0.8

These releases use the 0.8 config and core crates, which drop the "workflow" trigger word. In Flash, prompts that mention "workflow" are sent normally; use `/workflow <task>` to plan one.

## 0.5.2 (2026-12-10)

### Fixes

#### Remove the experimental Zerolang integration

Roder no longer ships the `roder zerolang` command, `zerolang_*` tools,
`zerolang` Cargo feature, or `zero-coder-edits` distribution profile. The
standalone Zero compiler and existing project files are unchanged.

## 0.5.1 (2026-12-09)

### Features

#### Preserve OpenRouter reasoning replay, session affinity, and WebSocket stale `previous_response_id` recovery

- Capture and replay `reasoning_details`, `reasoning_opaque`, and field-specific reasoning (`reasoning_content`, `reasoning`, `reasoning_text`) across all transcript orderings in `roder-ext-openai-chat-completions`, and add `ChatCompletionsRequestConfig::openrouter()` (`max_completion_tokens` + clamped `x-session-id` affinity).
- Emit clamped `x-session-id` from `OpenRouterDialect::conversation_id_header`, clear stale `previous_response_id` on fresh WebSocket connections, and recover from message-level stale `previous_response_id` rejections (including immediate socket close) in `roder-ext-openai-responses`.

## 0.5.0 (2026-11-30)

### Breaking Changes

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.4.1 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

## 0.4.0 (2026-11-04)

### Breaking Changes

#### Forward images through Chat Completions

Preserve user image URLs and inline base64 images in both Chat Completions
transports, and replay validated tool-result images after the complete batch
of tool responses in the shared streaming transport. Enable image input for
Hopper's built-in models.

`ChatMessage.content` is now a JSON value rather than a Rust string so it can
represent either text or multimodal content parts. Text-only wire messages
remain unchanged. Release compatible reverse dependencies together.

## 0.3.1 (2026-11-02)

### Fixes

#### Support native Chat Completions for custom inference providers

Custom endpoints can use Roder's native Rust Chat Completions transport with
`protocol = "chat_completions"`, including streaming answers and tool-call
round trips. Optional model IDs, deployed context-window limits, and tool-schema
allowlists make small-context endpoints easier to configure. Existing custom
Responses providers retain their defaults.

## 0.3.0 (2026-10-27)

### Breaking Changes

#### Release a coherent runtime API compatibility boundary

Adopt explicit shared-read/exclusive/coordinator scheduling, typed custom-provider
capabilities, and owned worktree metadata. Rust integrators must update
ToolExecutor implementations to execution_mode and initialize the new public
configuration and ownership fields.

Release the shared API's reverse dependency closure together so older consumers
cannot resolve patch-compatible packages that expose incompatible API types.
The CLI package also exports a Rust library, so its compatibility release is
0.4.0. Existing command-line use remains supported.

## 0.2.0 (2026-09-26)

### Breaking Changes

#### Release the Responses loop and Codex patch parity improvements as Roder 0.2, including dependent crates built against the new shared API. Isolate config-dependent tests from process environment and saved authentication. Update shell-include coverage to the current Plan process policy.

Breaking change: apply_patch accepts only the canonical patch argument and Codex patch syntax. Crate consumers must rebuild against the new shared API versions.

## 0.1.4 (2026-08-06)

### Fixes

#### Fix DeepSeek thinking mode reasoning in Ctrl+P and tool rollouts

DeepSeek models advertise real thinking efforts again, stream
`reasoning_content`, send the DeepSeek `thinking` toggle, and pass CoT back on
tool-call turns.

## 0.1.3 (2026-06-26)

### Fixes

#### Fix parallel tool calls on chat-completions providers (Kimi Code, etc.)

Coalesce a turn's parallel tool calls into a single assistant `tool_calls`
message followed by one `role: tool` message per id. Previously each tool call
was emitted as its own assistant message, so a turn with multiple tool calls
(e.g. several `write_file` calls at once) produced an invalid request and the
provider returned `400 ... tool_call_ids did not have response messages`.

#### Always pair tool calls with results in chat-completions requests

Harden the chat-completions message builder so an assistant `tool_calls` message
is ALWAYS immediately followed by exactly one `role: tool` message per id. Each
coalesced assistant message now emits its tool results right after it (looked up
by id, or a placeholder when none was recorded), and orphan tool results with no
matching call are dropped. This makes the request structurally valid even when a
result is missing or out of order (e.g. dropped during context compaction or a
partial/replayed transcript), fixing recurring `400 ... tool_call_ids did not
have response messages` errors on parallel tool calls (Kimi Code and other
OpenAI-compatible providers).

## 0.1.2 (2026-06-22)

### Fixes

- Stabilize Roder startup, streaming responses, and provider behavior

#### Kimi Code OAuth chat requests omit unsupported OpenAI-compat fields

OAuth turns on `api.kimi.com/coding/v1` no longer send `stream_options` or
`parallel_tool_calls`, which caused 400 responses on the managed Kimi Code API.
Adds configurable flags on the shared chat-completions helper and gates
`should_compact_transcript` to test builds only.

#### Show full provider error response body in the timeline detail popup

Chat Completions provider errors (e.g. Synthetic 502 Bad Gateway) previously
discarded the response body entirely and showed only a generic hint like
"provider server error; response body redacted". Now the error includes the
full response body after a separator, so clicking the error row (or pressing
Enter on it) opens the existing tool-detail popup with the complete provider
response text — the same popup used for shell output and file edits.

The auth credential (bearer token or api-key header value) is scrubbed from
the body before it enters the error message, so the popup is safe to share.
Bodies are capped at 4 KB to avoid unbounded error messages.

The TUI also makes `Error` timeline items selectable and clickable, routes
Enter on a selected error row to the detail modal, and renders the popup with
an "error details" title and "Response body" label when the source is a
provider error rather than a shell command.

## 0.1.1 (2026-06-15)

### Fixes

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.
