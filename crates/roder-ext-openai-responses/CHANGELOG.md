## 0.4.11 (2027-01-02)

### Fixes

#### Use Grok 4.7 across providers and apply its reasoning effort

Grok 4.7 is now the default OpenRouter model and is in the built-in Cursor model list. xAI and SuperGrok now send the reasoning effort you choose for Grok 4.7; before, it was ignored. On OpenRouter, Grok 4.7 and 4.6 offer low, medium, high and xhigh effort, with high as the default.

## 0.4.10 (2026-12-28)

### Fixes

#### Open the model menu instantly

Ctrl+P opens at once instead of waiting for every provider. Model lists come from `models-cache.json` and refresh in the background when they are stale, including Roder Cloud and custom providers, which used to fetch on every open. Listing models no longer tries to renew an expired SuperGrok sign-in. A failed refresh waits a minute before trying again, and providers no longer overwrite each other's cached lists.

## 0.4.9 (2026-12-22)

### Features

- `roder exec` now rejects unknown options, accepts `--effort`, `--service-tier` and `--verbosity`, adds piped input to a prompt given as an argument, and stops cleanly on SIGTERM or when its output is closed. `exec resume` honors `--model`, and `resume --last` stays in the current directory unless `--all` is given.

## 0.4.8 (2026-12-22)

### Fixes

- Turning reasoning off now works for OpenAI and Codex models that support it. Roder left the setting out of the request, so models such as GPT-6 Luna used their own default effort instead.

## 0.4.7 (2026-12-15)

### Fixes

- Offer Persistent reasoning for GPT-6.3 Astra in Roder and Flash, preserving server timing across tool calls.

## 0.4.6 (2026-12-11)

### Fixes

#### Replace older Astra entries with GPT-6.3 Astra

Offer GPT-6.3 Astra in the built-in OpenAI, Codex, and OpenRouter model
catalogs in place of older Astra entries. Keep retired Astra routes out of
discovered and cached model lists. New CLI setups using OpenAI or Codex also
select GPT-6.3 Astra.

## 0.4.5 (2026-12-10)

### Features

#### Compact idle conversations before their prompt cache expires

Roder schedules one background compaction when the last request used more than 35% of the model's context window and the provider supplies a cache lifetime. Resuming work cancels the pending timer.

## 0.4.4 (2026-12-09)

### Fixes

#### Preserve OpenRouter reasoning replay, session affinity, and WebSocket stale `previous_response_id` recovery

- Capture and replay `reasoning_details`, `reasoning_opaque`, and field-specific reasoning (`reasoning_content`, `reasoning`, `reasoning_text`) across all transcript orderings in `roder-ext-openai-chat-completions`, and add `ChatCompletionsRequestConfig::openrouter()` (`max_completion_tokens` + clamped `x-session-id` affinity).
- Emit clamped `x-session-id` from `OpenRouterDialect::conversation_id_header`, clear stale `previous_response_id` on fresh WebSocket connections, and recover from message-level stale `previous_response_id` rejections (including immediate socket close) in `roder-ext-openai-responses`.

## 0.4.3 (2026-12-08)

### Fixes

#### Add zero-config Auto model mode with refusal fallback, Claude Code mid-turn vision, external MCP forwarding, and workspace index/event-stream fixes

- Add zero-config `auto` model mode (`--model auto`, `provider = "auto"`, `ModelSelectionMode::Auto` with `auto_frontier` routing) that ranks authenticated frontier models across providers and honors accurate read-only Codex/Claude auth detection.
- Add automatic mid-turn cross-provider fallback in `roder-core` on upstream safety interruptions, early policy refusals, and unrecoverable provider errors (pruning refused output tails and clamping reasoning effort cleanly to the fallback model).
- Enable `tool_result_image_input` on `ClaudeCodeEngine`, return `MCPContent::Image` blocks from the Roder SDK MCP server for image tool results, and allow `read_file` to return image attachments for PNG/JPEG/GIF/WebP files instead of failing UTF-8 decoding.
- Forward external MCP servers from `$RODER_CONFIG_DIR/mcp.json` and `<workspace>/.mcp.json` into `ClaudeCodeEngine` (Stdio, SSE, HTTP) and `roder-cli` (`roder-ext-mcp` streamable HTTP).
- Guard `roder-code-index` and `roder-search` against scanning `/` and virtual mounts (`/proc`, `/sys`, `/dev`, `/run`), and deduplicate `ToolExecution` `ItemStarted` / `ItemCompleted` notifications in `roder-app-server`.

## 0.4.2 (2026-12-08)

### Features

#### Improve Responses/Codex fidelity, prompt cache isolation, and stdio throughput

- Add `TokenUsage::reasoning_tokens` (`output_tokens_details.reasoning_tokens`) and `RuntimeHints::prompt_cache_retention` to `roder-api` and wire them through `roder-ext-openai-responses` and `roder-ext-codex-backend`.
- Default OpenAI Responses function tools to `"strict": false`, map `ToolChoice::Any` to `"required"`, ensure `include: ["reasoning.encrypted_content"]`, propagate `prompt_cache_key` across subagents and `OpenAiDialect` (`thread_id` fallback), normalize Codex/GPT-6.2+ `stream_turn` instructions to leading `developer` messages, and add Codex HTTP `zstd` request compression, `session_id`, and sticky `x-codex-turn-state` capture/replay.
- Support `"response.done"` and graceful `"response.incomplete"` (`max_output_tokens` -> `Completed { stop_reason: Some("max_tokens") }`) in `roder-ext-openai-responses`, separate header timeout (`RODER_RESPONSES_HEADER_TIMEOUT_MS`) from SSE idle timeout, tune `roder-http-kit` pooled clients (`pool_max_idle_per_host(32)`, `tcp_nodelay(true)`), and coalesce stdio NDJSON stdout in `roder-cli`.

## 0.4.1 (2026-12-05)

### Fixes

#### Recover native compaction from oversized tool history

Retry rejected OpenAI and Codex compaction with smaller tool outputs without
rewriting the stored transcript. Long turns can compact again when they refill
the context window.

## 0.4.0 (2026-11-30)

### Breaking Changes

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.3.3 (2026-11-29)

### Fixes

- Release completed WebSocket sessions before same-thread compaction starts.
- Retry on a fresh connection when a Responses WebSocket reaches its 60-minute limit.

## 0.3.2 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

## 0.3.1 (2026-10-28)

### Fixes

#### Prevent duplicate model history in Responses continuations

Keep completed streamed output when the terminal response omits its output
items. WebSocket continuations now account for reasoning, assistant messages,
and tool calls already held by the provider instead of resending them alongside
`previous_response_id`.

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

### Features

#### Commit compaction only after completion and configure custom Responses capabilities

Failed or interrupted native compaction no longer installs an incomplete history
boundary. Retries preserve original context while reported usage remains billable.
The same transaction boundary applies to automatic compaction in ordinary turns,
retaining subsequent messages and eager tool-call results exactly once on replay
and restart.

Custom Responses providers can opt into V2 remote compaction and cap hosted search
at cached results with typed provider capabilities, without changing omitted defaults.

## 0.2.15 (2026-10-26)

### Fixes

#### Add GPT-6.1 Terra and retire GPT-6 Sol

Expose `gpt-6.1-terra` with a 1M context window and standard prices of $1 / $0.05 / $5 per 1M tokens. The default GPT model is now `gpt-6.1-sol`. `gpt-6-sol` stays resolvable but is hidden from selectors.

## 0.2.14 (2026-10-26)

### Fixes

#### Resume threads from topic events and scheduled follow-ups

Add agent tools and JSON-RPC methods for thread-scoped topic subscriptions,
one-shot reminders, recurring timer ticks, publication, inspection, and cancellation.
Deliver follow-ups into idle threads with retained conversation context, coalesce
pending work while busy, and stop abandoned watchers with expiration and delivery
limits. User interruption and thread archive discard pending subscriptions.

Subscriptions live in the harness process. Durable independent scheduled runs
continue to use the existing app-server automation scheduler.

Expose next tick and last admitted delivery timestamps for inspecting live watchers.

Fix Codex follow-up requests by sending volatile developer context with the supported
developer input role. Clarify nullable timer fields so one-shot reminders are not
accidentally registered as recurring timers.

Preserve exact integer types in Cursor MCP arguments so timer delays, delivery
limits, and TTL values pass runtime integer validation.

Tell final-delivery turns that their subscription is already exhausted, avoiding
redundant cancellation calls after one-shot reminders.

## 0.2.13 (2026-10-22)

### Features

#### Configure OpenAI Ultrafast mode

Set `[providers.openai] service_tier = "ultrafast"` to request Ultrafast mode
by default. Explicit per-request service tiers take precedence. The setting
applies to the OpenAI API provider and is also passed through generated remote
app servers.

## 0.2.12 (2026-10-17)

### Fixes

#### Prevent long history IDs from rejecting follow-up turns after switching providers

Normalize oversized response item IDs before replaying existing or compacted
history to OpenAI or Codex. Stable, bounded IDs preserve tool-call pairing and
WebSocket continuation while leaving saved history and SuperGrok requests intact.

#### Fix switching SuperGrok threads to OpenAI or Codex

Remove the incompatible reasoning status field when replaying history to OpenAI
or Codex, including restored compacted input. Preserve saved thread history and
the original fields when continuing with SuperGrok.

## 0.2.11 (2026-10-15)

### Fixes

#### Recognise upstream context overflow wrapped by OpenRouter

Decode canonical context-limit codes from the JSON string in an HTTP 400 error's `metadata.raw`. Preserve the upstream code and classify it as `ContextWindowExceeded` so hosts can compact and retry. Explicit outer error codes, malformed payloads, and other HTTP status policies keep their existing behavior.

## 0.2.10 (2026-10-14)

### Fixes

#### Let providers judge request size and recognise OpenRouter context overflow

Responses requests are sent exactly as built: the 15 MB client-side budget (`RODER_RESPONSES_MAX_REQUEST_BYTES`) and its shedding of older tool images are removed, so history is never rewritten on the wire and the provider prompt cache stays valid. HTTP 413 maps to `RequestTooLarge`, and OpenRouter's over-long prompt error (HTTP 400 with only a "maximum context length" message) maps to `ContextWindowExceeded`, so the runtime compacts in response instead of failing the turn. The runtime now also recovers from a typed `RequestTooLarge` or `ContextWindowExceeded` failure whose message has no recognisable wording (for example an empty HTTP 413).

## 0.2.9 (2026-10-14)

### Fixes

#### Pin OpenRouter conversations to one provider for prompt caching

OpenRouter requests now always carry a sticky-routing key: the runtime prompt cache key, or the turn's thread id when none is set, sent as `prompt_cache_key` and as `session_id` (truncated to OpenRouter's 256-character limit). OpenRouter then routes every turn of a conversation to the same upstream provider from the first request instead of scattering early turns across cold caches.

## 0.2.8 (2026-10-14)

### Features

#### Configure OpenRouter provider routing and service tiers

OpenRouter requests now route by price by default (`provider.sort = "price"`). `[providers.openrouter.routing]` and per-model `[providers.openrouter.model_routing."<slug>"]` tables replace that default and are sent as OpenRouter's `provider` object, so a model can be pinned to specific upstream providers (`only = ["deepinfra/fp8"]`, `allow_fallbacks = false`), capped with `max_price`, or sorted by throughput or latency; `routing = {}` restores OpenRouter's load balancing. `[providers.openrouter] service_tier` (`flex`, `priority`, `ultrafast`) is sent as the request's service tier, and a per-request runtime service tier now reaches OpenRouter as well.

## 0.2.7 (2026-10-11)

### Fixes

#### Honor the rate-limit retry policy for OpenRouter credit holds

Use the configured HTTP 429 retry eligibility for the recognized temporary HTTP 402 in-flight spending hold. Wait for Retry-After and resend identical inference input; permanent credit failures do not retry.

#### Recover temporary OpenRouter in-flight credit limits

Classify the structured HTTP 402 in-flight budget limit as retryable and retain Retry-After advice. Requests exceeding the whole credit budget, exhausted credits, and unrecognized payment failures remain non-retryable quota failures.

## 0.2.6 (2026-10-11)

### Fixes

#### Name the program embedding Roder in sign-in hints

Programs that embed the Roder runtime ship their own command line, so a hint
such as "run `roder auth login codex`" means nothing to their users.
`roder_api::cli_identity` lets the embedding program set its identity once at
startup with `set_cli_identity(CliIdentity { name, auth_login, auth_dir })`.

- Every sign-in hint (Codex, SuperGrok, Kimi Code, and Jev's text-model notes)
  now names the configured `auth_login` command, with `{provider}` replaced by
  the provider id. Roder's own default is `roder auth login {provider}`.
- The Codex, SuperGrok and Kimi Code token stores keep their files directly in
  the configured `auth_dir`. Without one they keep using `auth/` under Roder's
  data folder: `RODER_DATA_DIR`, else `RODER_CONFIG_DIR`, else `~/.roder`.
- Reading the identity before one is set uses Roder's defaults without fixing
  them, so an embedding program can still set its own afterwards.
- The Codex sign-in's busy-port error names the configured program.

## 0.2.5 (2026-10-10)

### Fixes

#### Refresh the OpenRouter model catalog and stop assuming server-side compaction

OpenRouter now ships 25 catalogued routes (Kimi K3, Claude 5.5 family, GPT-6.x,
Gemini 3.7/3.8 Flash, Grok 4.6/4.7, DeepSeek V4, Qwen 3.8, GLM 5.3, MiMo 2.6,
Mistral Large 4, Muse Spark) with the context windows, image support, and
reasoning efforts reported by the live `/models` listing. OpenRouter accepts
the OpenAI `context_management` field but does not compact server-side, so the
OpenRouter entries (including Grok 4.6, which previously claimed it) now compact
client-side at 90% of the window instead of overflowing. Routes that are only
discovered at runtime now offer reasoning efforts when OpenRouter reports that
they support reasoning.

## 0.2.4 (2026-10-10)

### Features

#### Responses engine reports tool-result image support and replays native computer notes

- Tool-result image support is reported per model through one helper shared with the request mapping. `forwards_tool_result_images` is exported for engines that delegate to the Responses engine.
- Native computer replay now sends a capped, untrusted-labelled notes message beside the screenshot of a successful computer call that has notes. Calls without notes replay unchanged.

### Fixes

#### Responses replay reads native computer notes from structured data

The Responses engine replays native computer notes from the structured `computer_notes` record instead of parsing the result text. The text-parsing path is removed.

## 0.2.3 (2026-10-10)

### Fixes

#### Enable provider-native tool search for GPT-6 point releases

Enable provider-native tool search for GPT-6 point releases such as gpt-6.1-sol, which previously matched only the gpt-6-* ids.

## 0.2.2 (2026-10-08)

### Fixes

#### Preserve native compaction across OAuth and routed turns

Codex OAuth sessions require provider-owned compaction. Defer automatic
compaction until routing selects the provider, and keep local fallback available
for custom Responses providers that do not implement OpenAI native compaction.

#### Keep OpenAI Responses compaction provider-owned

Use OpenAI native compaction for automatic, manual, and context-limit recovery,
including models absent from the local catalog. API-key and Codex subscription
requests both use the streamed `compaction_trigger` strategy on Responses.
Preserve the full input window and encrypted boundary with retained messages;
clear parent-turn output constraints during compaction. Propagate native failures
instead of replacing conversation state with Roder text summaries.

## 0.2.1 (2026-10-01)

### Features

#### Native OpenAI Responses computer use

Register the native `computer` tool for an explicitly bound CDP browser, execute
ordered action batches with retained per-thread sessions and cancellation
cleanup, and return original-detail `computer_screenshot` observations through
`computer_call_output`. Preserve native call identities through transcript
replay, WebSocket continuation, and ACP tool updates. Include an independent
real-browser protocol eval and a live OpenAI eval runner.

Accept the native API's nullable mouse modifiers. Initialize TLS and large
worker stacks in the live runner, preserve call execution order in its trace,
and independently verify the final browser UI and masked screenshot.

### Fixes

#### Preserve browser observations and execute Desktop input through CDP

Keep screenshot text and original resolution in Responses tool replay, including
when older images are removed to fit the request budget. Attach Chrome extension
screenshots to the model input. Use stable document-scoped refs, real CDP input,
validated typing targets, isolated script state, and explicit action failures in the Desktop fallback.
Isolate browser-use servers by thread, serialize actions with fresh page state,
and stop the owned process tree when an in-flight tool is cancelled. Cover
browser observations and permission rejection through the ACP transport.
Give each browser-use server a private profile and file directories, enforce
optional operator navigation ceilings, and bound agent steps. Preserve Desktop
tab identity across enumeration changes. Release held input and screenshot
masks on cancellation or failure, including sessions retained by their owner.

Cancel a pending Chrome bridge command on dispatch timeout or dropped futures,
and label the paired extension action observations as untrusted page data.

Support optional caller-defined Jev completion conditions checked against fresh
UI state. Reject premature model DONE and permit bounded fallback recovery;
report unverified model completion explicitly when no conditions were supplied.

#### Validate native browser registration and recover failed input cleanup

Declare the native computer tool in Chrome's extension manifest, reserve its
name from external function tools, and reconcile cancelled cached sessions.
Retry failed input releases before reusing a session and attempt all key, mouse,
and screenshot-mask cleanup independently. Scrub overlapping secrets and every
nested element observation. Reject malformed Desktop origin and tab settings,
check origin scope before resolving targets, and disable arbitrary eval under
an origin ceiling. Honor the configured eval provider endpoint, validate native
compaction, preserve generic image-reopen guidance, and accept documented empty
Jev completion conditions and sparse serialized controls.

## 0.2.0 (2026-09-26)

### Breaking Changes

#### Release the Responses loop and Codex patch parity improvements as Roder 0.2, including dependent crates built against the new shared API. Isolate config-dependent tests from process environment and saved authentication. Update shell-include coverage to the current Plan process policy.

Breaking change: apply_patch accepts only the canonical patch argument and Codex patch syntax. Crate consumers must rebuild against the new shared API versions.

### Fixes

#### Align apply_patch parsing, ordered line matching, custom-tool grammar, model routing, and streamed input with Codex. Use one canonical patch argument and Codex patch syntax for local and remote tools. Fix split UTF-8 SSE decoding, terminal completion, client tool-search continuation contracts and exhaustion, replay, pooled HTTP transport, and Retry-After handling. Retry transient sampling failures across runtime profiles, stop on terminal completion, reject silent EOF, preempt sampling on steering, and emit terminal failures once.

Persist completed messages, reasoning, search exchanges and tool effects during sampling. Execute opted-in reads eagerly through normal policy and authorization checks. Add task-scoped WebSocket pooling with verified delta continuation, interruption invalidation and HTTP fallback. Add provider-native, task-aware compaction, complete opaque-window replay, request byte/image guards, failure identifiers, streamed proposed patch progress, actual filesystem diffs and uncertainty-aware partial outcomes and rollback.

Require canonical completion from mock tool responses and keep sampling steering separate from turn cancellation, including immediate-interrupt races. Keep manual compaction and new input atomic for its target task. Prevent concurrent eager reads from deadlocking streamed item persistence. Default new evaluation runs to GPT-6-luna.

## 0.1.11 (2026-09-26)

### Fixes

#### Publish today's content under fresh crate versions

`roder-api` 0.1.21, `roder-core` 0.1.19, `roder-app-server` 0.1.17,
`roder-evals` 0.1.2 and `roder-ext-openai-responses` 0.1.10 were published to
crates.io on 2026-09-23 from a branch that predates the Codex agent backend,
the Jev browser tool, the Chrome bridge work and the Grok 4.7 catalog entries.
crates.io versions are immutable, so those numbers cannot carry the current
code and the registry copies do not match the git tags of the same version.

Bump them so the released content reaches crates.io under versions that
describe it. `roder-ext-jev` and `roder-ext-codex-backend` are bumped with
them: both are new crates whose first publish must depend on a registry
`roder-api` that actually contains `roder_api::backend`, which the 0.1.21
registry copy does not.

Adds the package-local READMEs both new crates need to publish.

## 0.1.10 (2026-09-26)

### Features

#### Per-turn OpenAI service tier (Fast mode), and GPT-6 Sol and Luna

A caller can now choose the OpenAI service tier for a turn.
`StartTurnRequest::service_tier_override` (for example `"priority"` for Fast
mode) is carried to every inference round of the turn as
`RuntimeHints::service_tier`. The OpenAI Responses provider sends it as the
top-level `service_tier` request field only on the OpenAI profile; OpenRouter,
xAI, and Fireworks never receive it. `None` keeps the provider default.

The tier OpenAI reports it actually served (`response.service_tier`) is recorded
on `TokenUsage::service_tier`, so a biller can tell a request that ran fast from
one that was downgraded to `"default"` under load. Both new fields are optional
and default to absent when older payloads are deserialized.

`StartTurnRequest` gains a public field, so code that builds it with a struct
literal must add `service_tier_override: None`.

The OpenAI/Codex catalog adds `gpt-6-sol` (efforts `low` through `max`, like
`gpt-6-astra`) and `gpt-6-luna` (efforts `low` through `max`, like
`gpt-5.6-luna`), so per-turn reasoning validation accepts them.

### Fixes

#### Select Codex as a complete agent backend for Roder

Add an extension service for complete agent backends and a Codex app-server implementation. Roder app-server maps its thread, turn, streaming event, and approval APIs to Codex, so existing Roder clients and the TUI can use Codex as the agent runtime.

Refresh GPT-6 and Claude Opus 5.5/Sonnet 5 catalog entries and map Codex token usage into Roder's turn counters.

## 0.1.9 (2026-09-12)

### Fixes

#### Add Gemini 3.7 Flash and Grok 4.6 to provider model catalogs

Expose Gemini 3.7 Flash and Grok 4.6 through native, Cursor, xAI, SuperGrok,
and OpenRouter integrations with provider-specific context windows and
reasoning controls. Retire Grok 4.5 and Grok Build from active catalogs.

## 0.1.8 (2026-08-20)

### Fixes

#### Explain streamed response failures

Include the response read failure kind, configured idle timeout, safe provider request identifier, and bounded cause chain when a Responses stream fails.

## 0.1.7 (2026-08-05)

### Fixes

#### Fixes

##### Include developer/ultra policy in OpenAI and xAI Responses `instructions`

Join stable `system` + `developer` into the Responses top-level `instructions`
field for OpenAI, Codex, xAI, and SuperGrok so ultra-mode multi-agent policy,
plan mode, goals, and other developer-slot addenda actually reach the model.
Keep per-turn `developer_context` as a leading input message outside the
stable prefix.

## 0.1.6 (2026-07-21)

### Features

#### Freeform apply_patch on the Responses custom-tool channel

Advertise `apply_patch` on the OpenAI Responses freeform/custom tool channel
(`type:"custom"`) for the gpt-5.5 family, matching the channel the model was
RL-trained to emit patches on. `ToolSpec` gains a `freeform_input_field` marker
(default `None`, so ordinary function tools are unchanged); the Responses
provider serializes marked tools as `type:"custom"`, parses `custom_tool_call`
outputs into the normal tool-dispatch path, and replays their results as
`custom_tool_call_output`. Non-gpt-5.5 models and every other provider keep the
JSON `type:"function"` shape. The `apply_patch` handler accepts both the JSON
`{ "patch": ... }` arguments and the raw freeform body.

#### Path-based `view_image` tool for vision tasks

Adds a native `view_image(path)` tool that mirrors Codex's semantics: it reads
an image file (png/jpeg/gif/webp, validated by magic bytes, capped at 10 MiB),
base64-encodes it, and returns it as an image content block in the tool result
so the model sees the pixels. It reads through the workspace backend, so it
works against both local and remote-runner workspaces.

- `roder-tools`: new `view_image` tool (registered alongside the builtin coding
  tools); a `read_bytes` method on the workspace backend for binary reads; and
  `media_attach` now degrades to actionable guidance (pointing at `view_image`)
  instead of hard-failing when called without raw base64 bytes, so it no longer
  burns the consecutive-tool-failure budget in headless/eval runs.
- `roder-api`: `VIEW_IMAGE_DISPLAY_KEY`, a reserved `display_payload` key that
  carries the image block from tool result to provider.
- `roder-ext-openai-responses`: `function_call_output` now forwards a
  `view_image` result as an `input_image` content block (when the model
  supports images), falling back to the plain string output otherwise.

### Fixes

#### Fix provider compaction thrashing and show token/duration summaries

Persist OpenAI/Codex compaction items as soon as the stream emits them so a
later SSE decode failure cannot drop the boundary and re-compact every round.
Surface before/after estimated tokens and elapsed time in the TUI and
app-server item stream.

#### Honor provider compaction boundaries

Drop pre-compaction history after OpenAI server-side compaction items so long sessions no longer re-send and re-compact the full window every request. Treat provider compaction as a local transcript boundary, and map Anthropic local context summaries correctly when the emergency client path runs.

## 0.1.5 (2026-07-09)

### Fixes

#### Add GPT-5.6 Codex models and Ultra mode

Expose GPT-5.6 Sol, Terra, and Luna plus GPT-5.4 in the OpenAI and Codex
catalogs, with the current context windows, defaults, and reasoning-effort
menus. Make Sol the default Codex model.

Keep Ultra as a first-class Roder effort for Sol and Terra while mapping it to
the provider's `max` wire effort. Ultra enables proactive, bounded multi-agent
delegation; lower Sol and Terra efforts remain explicit-request-only.

## 0.1.4 (2026-07-09)

### Fixes

#### Add Grok 4.5 to xAI and SuperGrok providers

Expose `grok-4.5` (500k context, default high reasoning, low/medium/high) as the
default model for both the `xai` API-key provider and SuperGrok OAuth. Keep
legacy Grok 4.3 / 4.20 and SuperGrok Build/Composer entries selectable.

## 0.1.3 (2026-06-22)

### Fixes

- Stabilize Roder startup, streaming responses, and provider behavior

#### Fix grok-composer-2.5-fast image input handling

The `grok-composer-2.5-fast` model does not support image inputs, but Roder's catalog
hardcoded `supports_images: true` for all xAI/SuperGrok models. The `xai_model` macro now
takes a `supports_images` parameter so non-vision models can correctly declare their
capabilities.

The OpenAI Responses provider engine now checks the model's `supports_images` flag before
emitting `input_image` content items in request payloads. This prevents the xAI API error:

  "Image inputs are not supported by this model."

`grok-composer-2.5-fast` is set to `supports_images: false`; all other Grok models keep
their previous `true` value.

## 0.1.2 (2026-06-16)

### Features

#### Fireworks AI inference provider

Add the first-party `fireworks` inference provider with account-scoped model ids, Fireworks-specific API-key configuration, OpenAI-compatible Responses transport, offline model metadata, model discovery, and app-server provider-list coverage.

## 0.1.1 (2026-06-15)

### Fixes

#### Fix xAI/SuperGrok Responses 400 on hosted web search

When using the xAI or SuperGrok provider with hosted web search enabled (cached or live), the Responses mapper was unconditionally emitting `"external_web_access"` on the `web_search` tool object. xAI's backend rejects this key with:

  Argument not supported: external_web_access

Now, for `ResponsesProviderProfile::Xai` (both direct `xai` key and `supergrok` OAuth), we emit a plain `{"type": "web_search"}` tool (the `external_web_access` flag is only sent for OpenAI/OpenRouter profiles that understand it).

The web search tool is still included when the runtime requests hosted web search, so Grok's native search should activate as before.

Updated an Xai profile mapping test to assert the key is omitted.

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.

#### SuperGrok: default to grok-build-0.1, add it to catalog, enable live /models discovery

- Change SuperGrok provider default_model to `grok-build-0.1`.
- Add `grok-build-0.1` (Grok Build) model entry under the `supergrok` provider (rich xAI capabilities: tools, structured, images, configurable reasoning; 256k ctx).
- `SuperGrokEngine::list_models` now plugs into the shared OpenAI-compatible `/models` + `/v1/models` discovery (using the live SuperGrok OAuth access token for Bearer auth). It uses the standard `~/.roder/models-cache.json` (respects RODER_MODELS_* envs for TTL/refresh/path), background refresh on stale, and falls back to the (now updated) static catalog on no-auth or error. This lets Roder surface the latest models and (basic) capabilities from xAI for SuperGrok subscribers without requiring Roder releases.
- Exposed the reusable `discover_models`, `cached_models`, `save_cached_models`, `cache_ttl`, `force_refresh_requested`, and `CachedProviderModels` from `roder-ext-openai-responses` (pub) so other xAI-flavored paths can reuse.
- Updated tests, docs, and examples to reference `grok-build-0.1` for SuperGrok. (Composer 2.5 remains a Cursor-native model.)
- Live validation with real SuperGrok token confirms `/models` returns (among others) `grok-build-0.1` + current Grok variants.
