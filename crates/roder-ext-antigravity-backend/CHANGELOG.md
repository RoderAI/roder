# Changelog

All notable changes to this package will be documented in this file.
## 0.1.8 (2026-12-15)

### Fixes

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

## 0.1.7 (2026-12-13)

### Fixes

#### Antigravity models report thinking levels and accept images

Every Antigravity model now lists its own thinking levels (for example Gemini 4 Neon offers low through xhigh), not only the model agy last selected. Orchestrator models still report no effort setting. Antigravity turns now send attached images to agy as ACP image prompt blocks instead of rejecting them.

#### Show images in reloaded Antigravity sessions

agy's `session/load` replays only the text of past prompts. Reloaded Antigravity threads now restore the images agy stored for each prompt, reading only that session's own upload folder, and also accept ACP `image` replay blocks.

## 0.1.6 (2026-11-30)

### Fixes

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.1.5 (2026-11-29)

### Fixes

#### Fix Antigravity ACP timeouts and missing tool details

- Long-running Antigravity turns no longer time out after 10 minutes. Cancellation still times out after 30 seconds, and startup and control requests have more time to finish.
- Completed tool calls show up even when Antigravity sends no separate start event. Restored history recovers tool inputs when Antigravity provides them in a later update.
- Added app-server regression coverage for restoring idle status and recording the failure after a backend disconnect.

Antigravity is available in builds with the `antigravity` feature, not the stock Base binary.

## 0.1.4 (2026-11-29)

### Fixes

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

## 0.1.3 (2026-11-28)

### Fixes

#### Run interactive Claude Code in the Roder conversation UI

Roder owns a hidden PTY and renders Claude Code's assistant text, tools,
permission requests, and supported questions in its ordinary chat UI.
Desktop clients use the same structured app-server conversation protocol.

Display Claude’s live working caption and token usage in Roder, and open its
native workflow and background subagent menus from slash commands.

## 0.1.2 (2026-11-28)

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

## 0.1.1 (2026-11-27)

### Features

#### Guided Antigravity installation and Google sign-in

Guide first-time Antigravity users through a TUI setup flow before starting a
conversation. Offer a verified, per-user managed runtime download when the CLI
is missing, show install progress, hand off to the official Google sign-in flow,
and verify account access before continuing. Noninteractive entry points never
install software or begin sign-in automatically.

Launch full-access Antigravity sessions with the official
`--dangerously-skip-permissions` option while preserving approval-enabled and
Plan modes.

#### Use Google Antigravity subscriptions through the official ACP runtime

Add `roder --backend antigravity` and subscription sign-in via the official
`agy acp` CLI. Discover models from the account, stream agent activity, and route
tool permissions through Roder without extracting tokens or falling back to
Gemini API-key billing. Make shared backend provider and approval labels work
with runtimes other than Codex.
