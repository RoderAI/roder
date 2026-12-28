## 0.8.1 (2026-12-28)

### Fixes

#### Choose the image model from the menu, and update Gemini

Ctrl+P has a new "Image model" screen with every OpenAI and Google image model. Your choice is saved and applies to running threads, and Roder uses it unless you ask for another model. If the provider has no API key yet, you can paste one there.

- Google images now default to Nano Banana 3, with sizes up to 8K and transparent backgrounds. Nano Banana 2.1 and Nano Banana 2 Lite are new too.
- Gemini and Vertex AI add Gemini Helium (the new default), Neon, Carbon, Hydrogen, 3.6 Flash and 3.5 Flash-Lite. Gemini 3.5 Flash, 3.7 Flash, 3 Flash Preview and 3.1 Flash-Lite Preview are no longer listed.
- Each Gemini model offers only the thinking levels Google accepts, including `xhigh` where supported.
- Gemini's thinking is shown as it works, and thinking tokens count as output in usage.
- A blocked prompt or an error in the middle of a Gemini reply is reported instead of ending the turn silently.
- The Gemini API key is no longer part of the request URL.

## 0.8.0 (2026-12-27)

### Breaking Changes

#### Plan workflows with /workflow

Typing the word "workflow" in a prompt no longer opens the workflow planner or takes over Enter and Esc. Use `/workflow <task>` to draft a workflow. The `trigger_word_enabled` setting and `RODER_DYNAMIC_WORKFLOWS_TRIGGER_WORD` variable are gone.

## 0.7.6 (2026-12-23)

### Fixes

#### Use a 500K context window for Claude models

Claude models on Anthropic and Claude Code now work to a 500,000-token context window, the same as
GPT and Codex models. Before, Roder showed 1M, while Claude Code compacted at its own limit.

The setting in Settings > Context window now covers Claude too. Set it to 1000000 to use the full
window.

## 0.7.5 (2026-12-23)

### Features

#### Switch web search providers without a restart

Choosing Firecrawl, Tavily, Perplexity or Parallel in Settings > Web search provider now applies
right away, in open threads too. So does going back to hosted search or turning it off.

The menu also shows where each API key comes from: a saved key, or an environment variable such as
`FIRECRAWL_API_KEY`. You can switch from a saved key to the variable there.

## 0.7.4 (2026-12-22)

### Features

#### Set web search API keys from the menu

Choose Firecrawl, Tavily, Perplexity or Parallel under Web search provider to paste its API key.
Ctrl+O opens the page where that provider creates keys. All four are now in the standard build, so a
saved key works after a restart. The menu lists only the providers that your build includes.

Ctrl+O on a model provider's key screen now opens that provider's own page. Most providers opened
OpenCode's site before.

## 0.7.3 (2026-12-22)

### Fixes

#### Ask a thread to do something on a schedule

Say "do this every 2 hours" or "check CI every weekday at 9" in a Roder Flash thread. Roder saves the schedule with the thread, runs it in the same conversation even with the window closed, and moves the thread to an **Automations** section in the sidebar. Pause or remove it from the thread's menu. The automations API also now opens its default store instead of failing on an unexpanded `~`.

## 0.7.2 (2026-12-15)

### Features

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

## 0.7.1 (2026-12-14)

### Fixes

#### Trim production dependencies

Move dependencies used by tests to dev-dependencies and drop the unused `async-stream` dependency from `roder-http-kit`.

## 0.7.0 (2026-12-13)

### Breaking Changes

#### Embed Cua Driver 0.75.4 in Roder on macOS

Local computer use no longer requires CuaDriver.app. Remove local `program` and `socket_path` settings and grant desktop permissions to the host running Roder. Remote Linux runner setup is unchanged.

## 0.6.0 (2026-12-10)

### Breaking Changes

#### Remove the experimental Zerolang integration

Roder no longer ships the `roder zerolang` command, `zerolang_*` tools,
`zerolang` Cargo feature, or `zero-coder-edits` distribution profile. The
standalone Zero compiler and existing project files are unchanged.

## 0.5.2 (2026-12-08)

### Features

#### Add zero-config Auto model mode with refusal fallback, Claude Code mid-turn vision, external MCP forwarding, and workspace index/event-stream fixes

- Add zero-config `auto` model mode (`--model auto`, `provider = "auto"`, `ModelSelectionMode::Auto` with `auto_frontier` routing) that ranks authenticated frontier models across providers and honors accurate read-only Codex/Claude auth detection.
- Add automatic mid-turn cross-provider fallback in `roder-core` on upstream safety interruptions, early policy refusals, and unrecoverable provider errors (pruning refused output tails and clamping reasoning effort cleanly to the fallback model).
- Enable `tool_result_image_input` on `ClaudeCodeEngine`, return `MCPContent::Image` blocks from the Roder SDK MCP server for image tool results, and allow `read_file` to return image attachments for PNG/JPEG/GIF/WebP files instead of failing UTF-8 decoding.
- Forward external MCP servers from `$RODER_CONFIG_DIR/mcp.json` and `<workspace>/.mcp.json` into `ClaudeCodeEngine` (Stdio, SSE, HTTP) and `roder-cli` (`roder-ext-mcp` streamable HTTP).
- Guard `roder-code-index` and `roder-search` against scanning `/` and virtual mounts (`/proc`, `/sys`, `/dev`, `/run`), and deduplicate `ToolExecution` `ItemStarted` / `ItemCompleted` notifications in `roder-app-server`.

## 0.5.1 (2026-12-08)

### Fixes

#### Add first-party Amazon Bedrock provider (`roder-ext-bedrock`)

Add the `roder-ext-bedrock` extension to Roder's `base` extension set with
ConverseStream SSE/EventStream streaming, AWS SigV4 and bearer API key auth,
tool call support, prompt caching, and catalog registration.

## 0.5.0 (2026-11-30)

### Breaking Changes

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.4.3 (2026-11-28)

### Features

#### OpenCode-style composer and Bypass as the default mode

The prompt composer is now a borderless tinted surface with a thick mode-colored left bar and a mode/model info line under the input. Roder now starts in Bypass mode unless `[policy_modes].default` or `--mode` says otherwise; Bypass is shown unlabeled and in neutral colors, while the former "Default" mode is labeled "Approve" and colored as an alternate mode. The bypass startup warning is now opt-in via `warn_on_bypass = true`.

## 0.4.2 (2026-11-28)

### Fixes

#### Choose Roder's extensions at build time

Each opt-in extension is now a Cargo feature on `roder` and
`roder-extension-host`. A build that leaves a feature off leaves that
extension out, along with its tools, providers and commands.

The default `base` build is what the released binary ships:

- Providers: OpenAI, Codex, Anthropic, Claude Code, Gemini, xAI, OpenRouter
  and roder.cloud.
- Core tools and extensions: plan mode, tasks, subagents, MCP,
  notifications, GitHub review, web search through Tavily, and the local and
  Docker runners.

The following are opt-in and no longer in the released binary:

- Providers: Vertex, OpenCode, Fireworks, Poolside, Cursor, Xiaomi MiMo,
  Kimi Code, Synthetic, DeepSeek and Hopper, plus the Antigravity backend.
- Tools: Zerolang, the `design_*` tools, Webwright, Jev, Chrome, browser-use
  and the desktop (cua) tools.
- Memory (including Honcho) and knowledge.
- Embeddings, image generation and speech.
- The Firecrawl, Parallel, Perplexity and Synthetic search backends.
- Hosted runners. `roder-dist-hosted` builds `base` plus the hosted runners.
- The MySQL and PostgreSQL session stores.

`--features full` builds everything. `make check-distributions` lints the
minimal, base and full builds. `roder-configure` now generates crates that
depend on `roder` with `default-features = false` and only the features
their profile needs.

The honcho memory backend, the MySQL and PostgreSQL session stores, an
explicit `web_search.provider` and `roder zerolang` fail with a "not built
into this Roder distribution" error when the build leaves them out.
`--browser-use` prints a warning instead.

API changes:

- `DefaultRegistryConfig::zerolang` takes `roder_config::ZerolangConfig`.
- The `SessionStoreConfig` Postgres and MySQL variants exist only with their
  features.
- The `design_*` tools moved from the built-in coding tools to
  `roder_tools::DesignToolsContributor`.

Starting the Codex app-server, the Antigravity CLI or the Zero binary now retries briefly when
the executable is still open for writing ("Text file busy"), as happens
right after it is updated in place. The retry is
`roder_api::spawn::spawn_retrying_busy`.

Other fixes:

- A config file Roder cannot read or parse now names its path in the error.
- `RedactedHttpError::body` is boxed.

## 0.4.1 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

## 0.4.0 (2026-11-27)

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

## 0.3.1 (2026-11-02)

### Features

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

### Features

#### Commit compaction only after completion and configure custom Responses capabilities

Failed or interrupted native compaction no longer installs an incomplete history
boundary. Retries preserve original context while reported usage remains billable.
The same transaction boundary applies to automatic compaction in ordinary turns,
retaining subsequent messages and eager tool-call results exactly once on replay
and restart.

Custom Responses providers can opt into V2 remote compaction and cap hosted search
at cached results with typed provider capabilities, without changing omitted defaults.

## 0.2.4 (2026-10-22)

### Fixes

#### Configure OpenAI Ultrafast mode

Set `[providers.openai] service_tier = "ultrafast"` to request Ultrafast mode
by default. Explicit per-request service tiers take precedence. The setting
applies to the OpenAI API provider and is also passed through generated remote
app servers.

## 0.2.3 (2026-10-14)

### Features

#### Configure OpenRouter provider routing and service tiers

OpenRouter requests now route by price by default (`provider.sort = "price"`). `[providers.openrouter.routing]` and per-model `[providers.openrouter.model_routing."<slug>"]` tables replace that default and are sent as OpenRouter's `provider` object, so a model can be pinned to specific upstream providers (`only = ["deepinfra/fp8"]`, `allow_fallbacks = false`), capped with `max_price`, or sorted by throughput or latency; `routing = {}` restores OpenRouter's load balancing. `[providers.openrouter] service_tier` (`flex`, `priority`, `ultrafast`) is sent as the request's service tier, and a per-request runtime service tier now reaches OpenRouter as well.

## 0.2.2 (2026-10-09)

### Features

#### Control browsers through the configured Cua desktop

Add exact-window browser binding, semantic snapshots with real tab images,
profile preparation, navigation, click, Unicode typing and session cleanup.
Browser capabilities belong to the thread's configured desktop runner and use
the same input policy. Existing-profile attachment is disabled by default and
requires both explicit Roder configuration and an independent driver grant.
Fresh refs are required after browser or native input; uncertain actions are
never replayed. Qualify Chrome on the full XFCE/X11 desktop in Blaxel.

#### Native Linux and macOS desktop computer use through Cua Driver

Enable runner-bound Cua desktop tools with observation, grounded pointer and
keyboard input, Unicode value replacement, window controls, permission gating and fresh
screenshots after actions. Reuse the thread's remote runner and credentials.
Keep screenshots intact through Responses, Anthropic, Gemini and ACP replay.
Read large driver results through the runner filesystem rather than truncated
Blaxel process stdout. Include pinned driver provisioning and a live native
calculator acceptance harness.

Add an explicitly selected local macOS backend using the signed CuaDriver app's
daemon. Preserve approvals and image replay, fence cancelled native input,
invalidate grounding across local sessions and daemon generations, and keep
large accessibility trees usable inline. Qualify native macOS Calculator via
the public Roder runtime plus an owned AppKit input fixture. Local macOS never
falls back from a remote runner thread. Exact semantic value replacement has
no delivery-mode argument on the shared canonical tool surface.

Include a full XFCE/X11 desktop workflow with native GUI app launching, file
drag, ODT creation/save/reopen and independent file grading. Add a local
read-only live screen viewer and preserve plain-text Linux driver refusals
without discarding their error status or replaying input.

## 0.2.1 (2026-09-29)

### Features

#### Add browser-use as an opt-in browser provider over stdio MCP

`roder --browser-use` or `[browser_use] enabled = true` exposes the open-source
browser-use local MCP server as `browser_use_*` tools. Roder launches it with
`uvx --from 'browser-use[cli]==0.13.10' browser-use --mcp` on the first call,
with a visible browser by default (`headless = true` to hide it), an
allowlisted environment, and only the OpenAI/Anthropic keys Roder already
holds, which are scrubbed from every result and error. Clicks and typing ask
for approval in default mode, the autonomous agent tool asks in default and
accept-all mode, and plan mode denies both. Page content is labeled untrusted.

`roder-ext-mcp` gains `McpStdioClient`, a stdio transport that runs the
server in its own process group, answers server pings, keeps a redacted
stderr tail for errors, and stops the whole group (including a browser the
server started) on shutdown, on drop, and, through a pid guard, when Roder
dies.

## 0.2.0 (2026-09-26)

### Breaking Changes

#### Release the Responses loop and Codex patch parity improvements as Roder 0.2, including dependent crates built against the new shared API. Isolate config-dependent tests from process environment and saved authentication. Update shell-include coverage to the current Plan process policy.

Breaking change: apply_patch accepts only the canonical patch argument and Codex patch syntax. Crate consumers must rebuild against the new shared API versions.

## 0.1.7 (2026-09-12)

### Fixes

#### Add Gemini 3.7 Flash and Grok 4.6 to provider model catalogs

Expose Gemini 3.7 Flash and Grok 4.6 through native, Cursor, xAI, SuperGrok,
and OpenRouter integrations with provider-specific context windows and
reasoning controls. Retire Grok 4.5 and Grok Build from active catalogs.

## 0.1.6 (2026-08-03)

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

## 0.1.5 (2026-07-21)

### Features

#### Eval loop persistence: continue past tool-failure limit and nudge on empty finalization

Adds two `[reliability]` knobs so eval-style runs keep working instead of
finalizing early:

- `continue_on_failure_limit` (default `false`): when a turn hits
  `max_consecutive_tool_failures`, reset the consecutive-failure counter, nudge
  the model to keep going, and continue the round loop instead of stopping.
  Bounded by `max_tool_failures_per_turn`, `max_model_calls_per_turn`, and the
  per-turn tool-round cap.
- `empty_tool_call_nudges` (default `0`): number of times a non-interactive/eval
  turn is nudged to verify completeness when the model returns a final message
  with no tool calls, before genuinely ending the turn.

Both default to the safe (off) behavior for interactive and plain
non-interactive runs; the `eval` runtime profile enables them by default
(`continue_on_failure_limit = true`, `empty_tool_call_nudges = 1`), and explicit
`[reliability]` config keys still override the profile defaults. Also strengthens
the eval-profile persistence instructions to keep working until the task is fully
solved and verified.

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

## 0.1.4 (2026-06-26)

### Features

#### Global agent-swarm rate-limit capacity governor

Add the global capacity-shrink / quiet-window recovery throttle for the
`agent_swarm` scheduler (roadmap 104, Task 3 follow-up), so a swarm backs off as
a whole under sustained provider rate limits instead of every child retrying in
parallel with only per-child backoff.

A shared `RateLimitGovernor` is inert until the first provider rate limit. On the
first rate limit it sizes a global capacity from the children that were active
when it hit, then shrinks by one; later rate limits shrink by one more (floor of
one) no more often than `rate_limit_shrink_interval_ms` (default 2000), and
launches are paced apart while throttled. After a quiet
`rate_limit_recovery_interval_ms` (default 180000, three minutes) with no rate
limit, the swarm recovers one unit of capacity. The normal-phase ramp, overlap,
ordering, and `max_concurrency` cap are unchanged.

New bounded config knobs (`[agent_swarm].rate_limit_shrink_interval_ms`,
`rate_limit_recovery_interval_ms`) and matching
`RODER_AGENT_SWARM_RATE_LIMIT_SHRINK_INTERVAL_MS` /
`RODER_AGENT_SWARM_RATE_LIMIT_RECOVERY_INTERVAL_MS` env overrides resolve the
windows. Covered by fake-clock (`tokio::time::pause`) tests for shrink, recovery,
and a sustained-rate-limit end-to-end run that completes in order without
deadlock.

## 0.1.3 (2026-06-26)

### Features

#### Agent-swarm mode

Add a Roder-native `agent_swarm` fanout tool and `/agent-swarm` (alias `/swarm`)
commands (roadmap phase 104). A lead model can launch many homogeneous
subagent tasks from one `prompt_template` (with the `{{item}}` placeholder) over
an `items` array, optionally resuming existing agents via `resume_agent_ids`,
and receives an ordered `<agent_swarm_result>` summary with completed/failed/
aborted counts and resumable agent ids. A bounded scheduler paces launches
(initial burst then one per interval), honors an optional concurrency cap,
preserves input order, and supports cooperative cancellation. Configure via
`[agent_swarm]` or `RODER_AGENT_SWARM_*` env. The `/agent-swarm on|off|status`
command toggles a persistent swarm reminder; `/agent-swarm <prompt>` runs one
swarm task.

#### Rate-limit-aware agent_swarm scheduling

Swarm children that fail with a provider rate limit are now requeued with
exponential backoff (default 3s, 6s, 12s, ... up to 4 retries) instead of
failing outright (roadmap 104, Task 3). The concurrency permit is held across
the backoff so a rate-limited swarm naturally throttles rather than hammering
the provider, and cancellation still wins promptly. Tunable via
`[agent_swarm].rate_limit_max_retries` / `rate_limit_base_backoff_ms` and the
`RODER_AGENT_SWARM_RATE_LIMIT_*` env vars (retries are clamped to a hard cap so
a swarm can never wait unboundedly).

## 0.1.2 (2026-06-24)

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
