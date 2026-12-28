## 0.6.12 (2026-12-28)

### Features

#### Sign in to Roder Cloud from the browser

`roder auth login roder-cloud`, `/auth roder-cloud` and Accounts in Flash now sign in through your browser and load the models on sale. App-server clients can call `auth/roder-cloud/login`, `status` and `logout`.

Roder Cloud turns now stream and can call tools, use images, reason and run at the `fast` and `ultrafast` service tiers. The built-in `roder.cloud/*` model names are gone, because the list comes from the service, and no base URL needs to be set.

## 0.6.11 (2026-12-28)

### Fixes

#### Choose the image model from the menu, and update Gemini

Ctrl+P has a new "Image model" screen with every OpenAI and Google image model. Your choice is saved and applies to running threads, and Roder uses it unless you ask for another model. If the provider has no API key yet, you can paste one there.

- Google images now default to Nano Banana 3, with sizes up to 8K and transparent backgrounds. Nano Banana 2.1 and Nano Banana 2 Lite are new too.
- Gemini and Vertex AI add Gemini Helium (the new default), Neon, Carbon, Hydrogen, 3.6 Flash and 3.5 Flash-Lite. Gemini 3.5 Flash, 3.7 Flash, 3 Flash Preview and 3.1 Flash-Lite Preview are no longer listed.
- Each Gemini model offers only the thinking levels Google accepts, including `xhigh` where supported.
- Gemini's thinking is shown as it works, and thinking tokens count as output in usage.
- A blocked prompt or an error in the middle of a Gemini reply is reported instead of ending the turn silently.
- The Gemini API key is no longer part of the request URL.

## 0.6.10 (2026-12-28)

### Fixes

#### Set up MCP servers from inside Roder

Ask Roder to add an MCP server and it can now do it by itself, without a restart. `/mcp`, or Ctrl+P and "MCP servers", shows every server with its state and tools, and lets you turn it on or off, sign in or out, reconnect or remove it. `roder mcp` does the same from a shell.

- Local servers (a `command`) now work with every model, not only Claude.
- `~/.roder/mcp.json` is read without setting `RODER_CONFIG_DIR`, and changes to it or to a project's `.mcp.json` apply right away.
- Servers that need a sign-in open the browser. Logins are stored privately and renewed automatically.
- A project server that runs a program or reads your environment stays off until you allow it.
- `${NAME}` in a server entry reads an environment variable.
- The terminal opens without waiting for MCP servers to answer.

## 0.6.9 (2026-12-24)

### Fixes

#### Make the runtime crates publishable to crates.io again

`roder-sandbox`, `roder-roadmap` and five other crates kept version 0.3.0 after moving to `roder-api` 0.5, so the 0.3.0 on crates.io did not work with current Roder crates. They are now 0.4.0. Every package README links to roder.sh.

## 0.6.8 (2026-12-23)

### Features

#### Ask a side question while Roder works

`/side` opens a side chat about the current conversation, even while a turn is running. `/btw` does
the same. The side chat can read and search files but not change them. The main thread never sees
it, and Esc closes and deletes it.

## 0.6.7 (2026-12-23)

### Features

#### Switch web search providers without a restart

Choosing Firecrawl, Tavily, Perplexity or Parallel in Settings > Web search provider now applies
right away, in open threads too. So does going back to hosted search or turning it off.

The menu also shows where each API key comes from: a saved key, or an environment variable such as
`FIRECRAWL_API_KEY`. You can switch from a saved key to the variable there.

## 0.6.6 (2026-12-22)

### Features

#### Set web search API keys from the menu

Choose Firecrawl, Tavily, Perplexity or Parallel under Web search provider to paste its API key.
Ctrl+O opens the page where that provider creates keys. All four are now in the standard build, so a
saved key works after a restart. The menu lists only the providers that your build includes.

Ctrl+O on a model provider's key screen now opens that provider's own page. Most providers opened
OpenCode's site before.

## 0.6.5 (2026-12-15)

### Features

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

## 0.6.4 (2026-12-15)

### Fixes

- Inspect an indented Chrome page outline, target controls by role and accessible name, reload a tab, and wait for visible or hidden elements in Flash.

## 0.6.3 (2026-12-14)

### Fixes

#### Load Flash chart and card instructions on demand

Flash now points to the built-in `flash-a2ui` skill in the Roder system prompt. The agent can read A2UI 1.0 examples when a chart or card is needed. Ordinary turns no longer carry a copy of the format guide.

## 0.6.2 (2026-12-14)

### Fixes

#### Manage saved conversations from the Flash thread menu

Right-click a thread to rename, pin, fork, copy, archive or delete it, or open its project folder in Finder or Terminal. Move a local Roder conversation to a different project while keeping its history and draft. To hide it from the current project, choose **Remove from project**. Search for **Restore thread** in **⌘K** to bring it back.

## 0.6.1 (2026-12-10)

### Features

- Add a native GPUI workspace with tabbed conversations and a persistent local app-server. Reattaching clients can recover outstanding questions and tool approvals.

## 0.6.0 (2026-12-10)

### Breaking Changes

#### Remove Design Mode from Roder

The `design/*` app-server methods and notifications, `design_*` agent tools,
and `design` Cargo feature are no longer available. Existing user design
documents are left on disk.

## 0.5.4 (2026-11-30)

### Features

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.5.3 (2026-11-29)

### Features

#### Use Pi as a Roder agent backend

Run the installed Pi coding agent through the TUI or app-server. Pi owns its
models, credentials, and tools; Roder exposes its streamed text and tool
output, usage, steering, and cancellation. Browse and resume Pi's saved
conversations in their original workspace. Attach inline images and answer Pi
extension dialogs without leaving Roder. Stream Pi's reasoning separately
from its answers, use Pi's native context compaction, and discover its
commands, templates, and skills in the slash-command picker. Saved threads
retain their Pi display names, images, and visible thinking. Pi turns require
Bypass mode. Copy or branch a saved Pi conversation without changing its
workspace or closing the original.
Rename the current Pi conversation without changing its prompt preview.
Inspect Pi's session totals and current context usage in the app-server.
Download Pi-generated HTML transcripts from the app-server or TUI.
App-server clients can also queue native Pi follow-ups within the active
turn. Clear Pi's pending input and recover the text as a draft, with or without interrupting the turn.
See live Pi queue counts without exposing unsent text in notifications.
Inspect or change Pi's native queue delivery modes from the TUI or app-server.
Configure Pi's automatic compaction and retry from the TUI or app-server.
Pi extension UI can also show notices, status, and widgets, set the title,
and suggest composer text without replacing a user draft.
Keep the app-server and TUI in sync when extensions change Pi's model or
thinking level. Reconnect a saved session after Pi disconnects without
leaving its previous turn or dialogs active.
Inspect Pi's native session tree through paginated entry metadata, and
cancel a provider retry without clearing Pi's queued input.
Use ephemeral Pi sessions without storing the conversation in Pi or
Roder's event journal.

## 0.5.2 (2026-11-28)

### Features

#### Run interactive Claude Code in the Roder conversation UI

Roder owns a hidden PTY and renders Claude Code's assistant text, tools,
permission requests, and supported questions in its ordinary chat UI.
Desktop clients use the same structured app-server conversation protocol.

Display Claude’s live working caption and token usage in Roder, and open its
native workflow and background subagent menus from slash commands.

## 0.5.1 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

## 0.5.0 (2026-11-27)

### Breaking Changes

#### Configure GPT and Codex context windows from TUI Settings

Use 500k-token default working context windows for GPT models that support
them. Add a persisted `model_context_window` preference with a numeric TUI
editor and reset-to-default action. Clamp each model's effective window to
its supported maximum and apply the same budget to context counters and
runtime compaction.

Rust integrators must rebuild against the updated Config, RuntimeConfig,
and settings response structs, which add the optional context-window
preference. Release their compatible reverse dependencies together.

## 0.4.2 (2026-11-26)

### Features

#### Keep prompts durable and thread history responsive

Record accepted prompts before interruptible execution and coordinate thread-list writes across processes. Bound hosted WebSocket backlogs, omit credentials from runner errors, and renew expired MCP sessions on the next request. Page terminal history on resume and preserve line endings when applying local and remote patches.

## 0.4.1 (2026-10-27)

### Features

#### Read thread history in bounded pages without loading complete snapshots

Add the read-only `thread/history/read` API with chronological item pages, opaque
exclusive cursors, item and byte budgets, and complete turn metadata. The local
JSONL store maintains a derived seek/projection index, allowing warm page reads
to deserialize only selected items instead of hydrating entire threads.

Index updates preserve streamed deltas and terminal outcomes. Older logs rebuild
the disposable index one committed record at a time. Unsupported stores report
their missing paging capability explicitly rather than silently loading full
snapshots. Generated method manifests expose the new API to SDK consumers.

## 0.4.0 (2026-10-27)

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

## 0.3.4 (2026-10-26)

### Features

#### ACP session tools, controls, images and discovery

Support injected stdio and streamable HTTP MCP servers, image prompts, saved
session listing, model selection and durable session-specific permission modes.
Apply Paseo host instructions as thread developer instructions and restore
existing sessions with matching tool bindings. Close MCP connections on session
close and orderly CLI shutdown.

Native `thread/state` and `thread/set_mode` accept an optional `threadId` for
scoped mode access. Stdio MCP clients accept a working directory; HTTP MCP
clients expose explicit session shutdown.

## 0.3.3 (2026-10-26)

### Features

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

## 0.3.2 (2026-10-25)

### Features

#### Restore and close persistent ACP sessions

Support ACP load with history replay, resume without replay, and close with turn
drain and live resource release. Preserve persisted conversations and validate
their workspace when reconnecting. Add native thread/unload and cancel pending
permission callbacks during close.

## 0.3.1 (2026-10-22)

### Features

#### Set inference service tiers per thread or turn

Accept `serviceTier` on `thread/start` and `turn/start`, and add
`thread/set_service_tier` to update or clear the persisted thread default.
Turn overrides take precedence over thread settings and provider config.
Thread read/list expose the persisted tier, and conversation forks inherit it.
Both SDKs expose creation defaults, per-turn overrides, and a thread setter.

## 0.3.0 (2026-10-03)

### Breaking Changes

#### Bind hosted external tools to one authenticated connection

Hosted external tool threads require an executor binding before a turn starts.
Only that connection receives execution requests and may resolve them with the
current lease and turn. Disconnect, unbind, and takeover terminate pending
requests. Metadata readback supports recovery without replaying effects.
The TypeScript SDK adds a generic executor helper with cancellation and duplicate
request suppression for hosts that own their existing notification loop.

Custom TypeScript transports expose a synchronous closedSignal so executor callbacks abort immediately on transport loss. The unused local startupTimeoutMs option is removed.

Release the reverse dependency closure together so registry builds share the new protocol and core types.

## 0.2.0 (2026-09-26)

### Breaking Changes

#### Release the Responses loop and Codex patch parity improvements as Roder 0.2, including dependent crates built against the new shared API. Isolate config-dependent tests from process environment and saved authentication. Update shell-include coverage to the current Plan process policy.

Breaking change: apply_patch accepts only the canonical patch argument and Codex patch syntax. Crate consumers must rebuild against the new shared API versions.

## 0.1.13 (2026-09-26)

### Features

#### Make the Chrome browser bridge usable end to end

Everything the browser extension can do is now reachable from a JSON-RPC client
and from the model, and the host's permission mode actually reaches the browser.

App-server methods: `chrome/tabs/open`, `chrome/tabs/close`, `chrome/tabs/group`,
`chrome/page/getText`, `chrome/debug/attach`, `chrome/debug/detach`,
`chrome/recording/start`, `chrome/recording/stop`.

Model tools: `chrome_tabs_group`, `chrome_page_text`, `chrome_highlight`,
`chrome_select`, `chrome_debug_attach`, `chrome_debug_detach`.

`chrome/enable` and `chrome/setMode` now push the mode to the extension as a
`session/mode` command. Previously the host recorded the mode locally while the
extension stayed in its own mode, so `chrome/setMode { control }` left every
click, keystroke and navigation refused by the browser side. The mode can only
narrow what runs; the extension's user-set capability ceiling and its per-origin
site permissions are unchanged.

`chrome_page_snapshot`'s `include` schema advertised a non-existent `aria`
section and omitted `text` and `controls`, so a model following the schema got a
snapshot with no page text and no interactive elements. It now matches the
extension: `text`, `controls`, `forms`, `iframes`, `boxes`.

Also restores the sorted order of the method manifest, which
`thread/set_ultra_mode` had broken.

## 0.1.12 (2026-08-05)

### Features

#### Add Ultra mode as a first-class multi-agent mode for any model

Make Codex Ultra's proactive multi-agent policy a concrete Roder mode
(`/ultra`, `thread/set_ultra_mode`, `settings/get.ultraMode`,
`ultra/modeChanged`), available for every model — not only Sol/Terra Ultra
reasoning effort. Sol/Terra Ultra effort still maps to max wire effort and
enables proactive multi-agent without requiring the mode flag.

Also: `task` / `agent_swarm` children inherit the parent thread's live
provider+model (so SuperGrok stays on grok-4.5), and lane `max_concurrent`
can be raised per request for large fanouts instead of hard-failing at the
old scout cap of 4.

## 0.1.11 (2026-08-03)

### Features

#### Add `/review`: a read-only review sub-turn with structured findings and pluggable review publishers

`/review` runs a detached, read-only reviewer over the working diff, a base
branch, a commit, or a free-form scope, and returns prioritized findings with
file/line locations. Findings render in a new TUI panel where they can be kept
or dropped, and are exposed over the app-server as `review/start`,
`review/publish`, and `review/publishers/list` plus `review/started`,
`review/completed`, `review/failed`, and `review/published` notifications.

Publishing goes through a new `ReviewPublisher` extension service. The
first-party `roder-ext-github-review` publisher submits findings as GitHub pull
request review comments over the `gh` CLI or the REST API, with diff-hunk
prefiltering and a dry-run mode. Configure it under `[review]` and
`[review.publishers.github]`. Each `[review.publishers.<id>]` block is stored
opaquely and parsed by the publisher's own crate, so adding a platform does not
change the core config types.

Also fixes `roder app-server`, which built its Tokio runtime in current-thread
mode. Providers that bridge a synchronous callback back into async work call
`tokio::task::block_in_place`, which panics outright on a current-thread
runtime, so the `claude-code` provider aborted the server on its first
Roder-executed tool call. The app-server now uses a multi-threaded runtime like
the TUI entry point.

## 0.1.10 (2026-07-21)

### Features

#### Hosted browser authentication and request policy seams

Allow hosted deployments to resolve external bearer credentials into dynamic
tenant contexts, authenticate browser WebSockets through the
`roder.remote.v1` subprotocol, and apply a deployment request policy that can
rewrite or deny JSON-RPC calls before dispatch. Hosted health probes remain
unauthenticated for deployment schedulers.

Open hosted sockets now revalidate their bearer before every request and on a
bounded timer while idle, so external credential expiry and service-account
revocation stop request dispatch and notification delivery without waiting for
the client to reconnect or send another message. The gateway periodically
evicts idle tenant runtimes and stops that lifecycle loop during shutdown.

Externally resolved tenant ids now map to collision-resistant data directories;
existing lowercase slug tenant directories retain their original paths.

`turn/start` can now refresh a thread's volatile MCP bearer token without
persisting the credential in thread metadata.

## 0.1.9 (2026-07-21)

### Features

#### Add bounded lifecycle recovery, cleanup proof, and shutdown diagnostics

Roder now persists redacted per-turn lifecycle records, reconciles interrupted
turns after restart, and reports bounded cleanup ownership rather than treating
an aborted runtime task as proof that provider work was reaped. Local process
tasks drain through graceful signal, forced kill, and reap; remote tasks use the
remote runner cancellation API; and the Claude Code provider uses a vendored SDK
cleanup path with offline real-child regression coverage.

The app-server adds lifecycle notifications, `runtime/drain`, and
`lifecycle/metrics`; the CLI and TUI expose durable recovery state. A shared
`[lifecycle]` configuration controls shutdown budgets, task policy, bounded
process diagnostics, and compatible legacy shutdown fallbacks.

## 0.1.8 (2026-07-10)

### Features

#### Match Codex V2 Ultra agent lifecycle semantics

#### Added

- Added Codex V2-style canonical agent trees, full/empty/last-N context forks,
  nested agents, reusable follow-up turns, mailbox-aware waiting, and
  non-destructive interruption.
- Added exact parent model, provider, Ultra reasoning, workspace, policy, tool,
  runner, and live developer-context inheritance for spawned agents.
- Added full `team/started`, `team/member/started`, and terminal result details
  to the app-server protocol.

#### Changed

- `send_message` now queues coordination without starting an idle agent, while
  `followup_task` starts or steers the existing canonical agent thread.
- Child final results and terminal errors are delivered automatically to their
  direct parent, and completed identities remain available for later work.
- Inter-agent delivery now uses typed `MESSAGE`, `NEW_TASK`, and `FINAL_ANSWER`
  envelopes with canonical sender and recipient paths.

#### Fixed

- Fixed spawn-capacity, completion/follow-up, interruption, mailbox batching,
  acknowledgement, restart, and wait races found by comparison with Codex V2
  and Claude Code agent workflows.
- Prevented full-history children from replaying parent orchestration by making
  the newest `NEW_TASK` payload the authoritative child assignment.
- Preserved spawn-time live instructions, developer context, and model
  selection across reusable follow-up turns.
- Prevented interrupted-turn mailbox reservations from stranding queued
  messages or accepting stale delivery acknowledgements.
- Bounded recursive agent paths to five levels below `/root`, rejecting deeper
  spawns before creating team or thread state.

## 0.1.7 (2026-06-30)

### Features

#### Dependency refresh and runner lifecycle method manifest

Register the `runners/pause`, `runners/resume`, `runners/detach`, and
`runners/rejoin` methods in the app-server method manifest and regenerate the
checked-in JSON schema and the TypeScript/Python generated client types so they
expose the runner lifecycle surface.

Refresh dependencies across the workspace and SDKs after validating each change:

- Rust: semver-compatible lockfile updates plus major bumps of `which`
  (6 -> 8), `tokio-tungstenite` (0.28 -> 0.29), `rcgen` (0.13 -> 0.14),
  `rusqlite` (0.38 -> 0.40), and `sqlx` (0.8 -> 0.9). Fixed a `time` 0.3.52
  deprecation (`format_description::parse` -> `parse_borrowed`). The
  `agent-client-protocol-schema` 1.x major is deferred because it renames the
  ACP type surface and needs a dedicated ACP-compliance migration.
- TypeScript/edit-tools: bump `@types/node` to v26.
- Python SDK: refresh the uv lock (anyio, pytest, pyright, idna).

## 0.1.6 (2026-06-30)

### Features

#### Blaxel sandbox runner with pause, resume, detach, and rejoin

Replace the placeholder Blaxel runner passthrough with a first-party Blaxel
Sandboxes provider that drives the real control-plane (`/sandboxes`) and
per-sandbox (process/filesystem/preview) REST APIs.

The remote-runner contract gains optional, defaulted lifecycle support so a
runner-bound thread can pause its sandbox toward standby, resume it, fully
detach (releasing the local session while keeping the sandbox alive), and
rejoin the same sandbox from persisted thread state — including across a
process restart, with no orphan sandbox creation. New `RunnerCapabilities`
flags (`pausable`, `detachable`) and `RemoteRunnerSession`/`RemoteRunnerProvider`
methods (`pause`, `resume`, `detach`, `rejoin_session`) default to no-op/false so
existing providers are unchanged.

Exposed through new app-server JSON-RPC methods (`runners/pause`,
`runners/resume`, `runners/detach`, `runners/rejoin`) and a `roder runners` CLI.
The Blaxel credential is sourced from the environment (`BLAXEL_API_KEY` /
`BL_API_KEY`, with `BL_WORKSPACE`) and never written to session state.

A selected runner now actually routes coding tools into the sandbox: a
runtime-level destination (TUI runner picker or config `default_destination`)
auto-binds new threads when the provider advertises a default workspace via the
new `RemoteRunnerProvider::default_workspace` (Blaxel opts in; other providers
are unchanged). Verified live end to end against a real Blaxel account: TUI
shell/file tools execute inside an Alpine sandbox, and pause/resume/detach/rejoin
work through the CLI.

## 0.1.5 (2026-06-26)

### Features

#### Per-thread agent-swarm mode

Scope agent-swarm mode to a single thread instead of the whole runtime (roadmap
104 follow-up), so toggling swarm mode on one thread no longer leaks the swarm
reminder into other threads sharing the runtime — aligning swarm mode with the
per-thread `thread/*` contract.

The runtime keeps a per-thread override map alongside the global default
(mirroring the team per-member policy-mode idiom): `set_agent_swarm_mode_for_thread`
stores the override and emits `AgentSwarmModeChanged` with the real `thread_id`,
and `effective_agent_swarm_mode_for_thread` resolves the per-thread override or
falls back to the runtime-global default; the turn loop now consults it. The
`thread/set_agent_swarm_mode` app-server method gains an optional `threadId`
(present -> per-thread, absent -> global, preserving legacy behavior) echoed back
in the result, and the TUI passes its current thread id. `settings/get` continues
to expose the global default. Covered by runtime unit tests (per-thread
isolation, off-override-wins, real-thread-id event) and an app-server e2e test.

## 0.1.4 (2026-06-26)

### Features

#### Server-side agent-swarm mode

Move agent-swarm mode from TUI-only client state to runtime/app-server state so
every client benefits (roadmap 104). Adds the `thread/set_agent_swarm_mode`
app-server method, an `agentSwarmMode` field on `settings/get`, and an
`AgentSwarmModeChanged` event. When swarm mode is active the runtime injects the
canonical swarm reminder into each turn's developer instructions
(`Runtime::set_agent_swarm_mode` + `apply_agent_swarm_mode`), so the model is
nudged toward the `agent_swarm` fanout tool regardless of which client drove the
turn. The TUI now toggles swarm mode through the method and no longer prepends
the reminder client-side. Also fixes two pre-existing method-manifest ordering
issues (`auth/kimi-code/*`, `thread/compact`).

#### Per-thread MCP bearer token

Let a remote client scope a thread's MCP tool calls to a specific identity (for
Vex: a per-user, per-organization capability token). The client forwards the
token via a new `mcpAuthToken` field on `thread/start`; the app-server records
it in an in-memory `roder_api::mcp_auth` registry keyed by thread id, and the
MCP tool extension reads it during execution to authenticate that thread's tool
calls (falling back to the process default when absent). Tokens are short-lived
and re-supplied on each `thread/start`.

## 0.1.3 (2026-06-24)

### Features

#### Manage external web-search providers from the TUI

Extend the "Web search provider" settings submenu to list the external provider
router options (firecrawl, tavily, perplexity, parallel, synthetic) alongside
the hosted modes, showing each provider's enabled and API-key-configured status
and the active selection. Selecting an external provider persists
`[web_search] mode = "external"`, the chosen `provider`, and enables that
provider's sub-section in user config (applies on restart).

The same hosted modes and external providers are also selectable from the
`Ctrl+P` command palette, and both the menu and palette fall back to reading
providers directly from user config when app-server settings are unavailable.

`settings/get` and `settings/set_web_search` now report the external-router
snapshot via `WebSearchSettings { external_enabled, external_provider, providers }`
and accept an optional `external_provider` selection. New `roder-config`
helpers (`save_web_search_external_provider`, `WebSearchConfig::provider_configured`,
`WebSearchConfig::router_snapshot`, `web_search_router_snapshot`) back the
persistence, status checks, and config-only fallback.

Synthetic web search now auto-configures from the synthetic inference provider:
because both share `SYNTHETIC_API_KEY`, pasting the synthetic provider key
(`providers/configure`) makes the synthetic search provider report as
`key configured`, enables its `[web_search.synthetic]` sub-section, and lets it
resolve the borrowed key at runtime — no separate web-search key entry needed.

## 0.1.2 (2026-06-16)

### Fixes

- Improve context compaction across phases 2–4: prune old tool outputs before full compaction, add LLM state-snapshot summarization with verify/reject, hysteresis coalescing, `/compact` via `thread/compact`, `context.compaction_skipped` metrics, and a Grok-style loop regression fixture. Phase 1 fixes remain: compaction boundary on load, once-per-turn guard, ProviderMetadata exclusion from token estimates, and suffix retention from the last user message.

#### Added first-class `kimi-code` (aliases: `kimi`, `moonshot`) inference provider and `roder-ext-kimi-code` crate.

- Kimi Code subscription OAuth uses the managed API (`api.kimi.com/coding/v1`) with Kimi device headers and `kimi-code-cli` User-Agent; API keys still use Moonshot Open Platform (`api.moonshot.ai/v1`).
- Catalog entry + `kimi-for-coding` model (K2.7 Code).
- Device OAuth against `auth.kimi.com` with `roder auth login kimi-code`, TUI/app-server `auth/kimi-code/*`, and token storage under `~/.roder/auth/kimi-code.json`.
- API key fallback via env/config (`KIMI_CODE_API_KEY`, `RODER_KIMI_CODE_API_KEY`).
- Registered via extension host (always available, like SuperGrok).
- Docs: `docs/roder-kimi-code-provider.md`.
- Live smoke test added (opt-in via `RODER_KIMI_CODE_LIVE=1`).

## 0.1.1 (2026-06-15)

### Features

#### First-party image generation providers (OpenAI GPT Image and Google Gemini Nano Banana)

Provider-neutral image generation through the core media API: an image-capable
`MediaGenerationRequest`/multi-output `MediaGenerationResponse` contract, a new
`ProvidedService::MediaGenerator` extension service, a runtime media generation
service backing the canonical `media_generate_image` tool with a deterministic
offline fallback, new `roder-ext-openai-images` (`gpt-image-2` plus legacy ids)
and `roder-ext-google-images` (Nano Banana 2/Pro/base) provider crates,
`[media.image_generation]` config, `media/image/providers/list` and
`media/image/generate` app-server methods, `roder media` CLI commands, palette
entries, and regenerated schemas/SDK stubs. Live provider smokes stay opt-in
behind `RODER_OPENAI_IMAGE_LIVE` / `RODER_GEMINI_IMAGE_LIVE`.

#### One-command Roder package install (`roder install npm:/git:/path`)

Roder packages bundle process extensions, skills, slash commands, and themes
behind a root `roder.toml` manifest. Install from npm, git (shorthand, SSH,
raw URLs, pinned refs), or local paths; manage with `roder packages
list|resources|enable|disable|approve|filter|sync|init`, `roder remove`,
`roder update`, and ephemeral `-e` loading. Resources surface through the
existing skills/commands/theme registries; the process-extension protocol
gains manifest-declared tool providers served over `tools/call`. New
app-server `packages/*` methods, a `/packages` builtin, and a Packages
palette section round out the surfaces. npm lifecycle scripts stay disabled
unless `--allow-scripts` is passed, and package process extensions never
launch before explicit approval.

### Fixes

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.
