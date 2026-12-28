# Changelog

## 0.3.6 (2026-12-28)

### Features

#### Sign in to Roder Cloud from the browser

`roder auth login roder-cloud`, `/auth roder-cloud` and Accounts in Flash now sign in through your browser and load the models on sale. App-server clients can call `auth/roder-cloud/login`, `status` and `logout`.

Roder Cloud turns now stream and can call tools, use images, reason and run at the `fast` and `ultrafast` service tiers. The built-in `roder.cloud/*` model names are gone, because the list comes from the service, and no base URL needs to be set.

## 0.3.5 (2026-12-28)

### Fixes

#### Choose the image model from the menu, and update Gemini

Ctrl+P has a new "Image model" screen with every OpenAI and Google image model. Your choice is saved and applies to running threads, and Roder uses it unless you ask for another model. If the provider has no API key yet, you can paste one there.

- Google images now default to Nano Banana 3, with sizes up to 8K and transparent backgrounds. Nano Banana 2.1 and Nano Banana 2 Lite are new too.
- Gemini and Vertex AI add Gemini Helium (the new default), Neon, Carbon, Hydrogen, 3.6 Flash and 3.5 Flash-Lite. Gemini 3.5 Flash, 3.7 Flash, 3 Flash Preview and 3.1 Flash-Lite Preview are no longer listed.
- Each Gemini model offers only the thinking levels Google accepts, including `xhigh` where supported.
- Gemini's thinking is shown as it works, and thinking tokens count as output in usage.
- A blocked prompt or an error in the middle of a Gemini reply is reported instead of ending the turn silently.
- The Gemini API key is no longer part of the request URL.

## 0.3.4 (2026-12-28)

### Fixes

#### Set up MCP servers from inside Roder

Ask Roder to add an MCP server and it can now do it by itself, without a restart. `/mcp`, or Ctrl+P and "MCP servers", shows every server with its state and tools, and lets you turn it on or off, sign in or out, reconnect or remove it. `roder mcp` does the same from a shell.

- Local servers (a `command`) now work with every model, not only Claude.
- `~/.roder/mcp.json` is read without setting `RODER_CONFIG_DIR`, and changes to it or to a project's `.mcp.json` apply right away.
- Servers that need a sign-in open the browser. Logins are stored privately and renewed automatically.
- A project server that runs a program or reads your environment stays off until you allow it.
- `${NAME}` in a server entry reads an environment variable.
- The terminal opens without waiting for MCP servers to answer.

## 0.3.3 (2026-12-23)

### Features

#### Ask a side question while Roder works

`/side` opens a side chat about the current conversation, even while a turn is running. `/btw` does
the same. The side chat can read and search files but not change them. The main thread never sees
it, and Esc closes and deletes it.

## 0.3.2 (2026-12-15)

### Features

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

## 0.3.1 (2026-12-14)

### Fixes

#### Manage saved conversations from the Flash thread menu

Right-click a thread to rename, pin, fork, copy, archive or delete it, or open its project folder in Finder or Terminal. Move a local Roder conversation to a different project while keeping its history and draft. To hide it from the current project, choose **Remove from project**. Search for **Restore thread** in **⌘K** to bring it back.

## 0.3.0 (2026-12-10)

### Breaking Changes

#### Remove Design Mode from Roder

The `design/*` app-server methods and notifications, `design_*` agent tools,
and `design` Cargo feature are no longer available. Existing user design
documents are left on disk.

## 0.2.7 (2026-11-29)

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

## 0.2.6 (2026-11-28)

### Features

#### Run interactive Claude Code in the Roder conversation UI

Roder owns a hidden PTY and renders Claude Code's assistant text, tools,
permission requests, and supported questions in its ordinary chat UI.
Desktop clients use the same structured app-server conversation protocol.

Display Claude’s live working caption and token usage in Roder, and open its
native workflow and background subagent menus from slash commands.

## 0.2.5 (2026-11-27)

### Fixes

#### Claude Code context meter shows the context, not the turn's total spend

Claude Code runs its own agent loop, and its turn result sums the usage of
every API request in the turn. The TUI context meter read that sum, so a turn
with one tool call showed about twice the real context (209% of the window on
Claude Code Haiku).

- `TokenUsage` has a new optional `context_tokens` field: the prompt plus
  output of the step's latest model request. `TokenUsage::context_window_tokens()`
  returns it, or `total_tokens` when a provider does not set it.
- The Claude Code provider sets `context_tokens` on the turn's usage from the
  last request it saw. Turn and thread token totals still count every request.
- The TUI context meter and context breakdown use the latest request.
- Claude Haiku 5.5 (`claude-haiku-5-5`, direct and through Claude Code) and the
  Claude Code `haiku` alias now have a 1M token context window, up from 200K.
  Claude Haiku 4.5 stays at 200K.

## 0.2.4 (2026-11-27)

### Fixes

#### Expose configurable GPT context windows in SDK method helpers

Regenerate the app-server method catalog so TypeScript and Python clients can
set a native GPT context-window override or reset it to the model default.

## 0.2.3 (2026-11-26)

### Features

#### Keep prompts durable and thread history responsive

Record accepted prompts before interruptible execution and coordinate thread-list writes across processes. Bound hosted WebSocket backlogs, omit credentials from runner errors, and renew expired MCP sessions on the next request. Page terminal history on resume and preserve line endings when applying local and remote patches.

## 0.2.2 (2026-10-27)

### Fixes

#### Read thread history in bounded pages without loading complete snapshots

Add the read-only `thread/history/read` API with chronological item pages, opaque
exclusive cursors, item and byte budgets, and complete turn metadata. The local
JSONL store maintains a derived seek/projection index, allowing warm page reads
to deserialize only selected items instead of hydrating entire threads.

Index updates preserve streamed deltas and terminal outcomes. Older logs rebuild
the disposable index one committed record at a time. Unsupported stores report
their missing paging capability explicitly rather than silently loading full
snapshots. Generated method manifests expose the new API to SDK consumers.

## 0.2.1 (2026-10-22)

### Features

#### Set inference service tiers per thread or turn

Accept `serviceTier` on `thread/start` and `turn/start`, and add
`thread/set_service_tier` to update or clear the persisted thread default.
Turn overrides take precedence over thread settings and provider config.
Thread read/list expose the persisted tier, and conversation forks inherit it.
Both SDKs expose creation defaults, per-turn overrides, and a thread setter.

## 0.2.0 (2026-10-03)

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

## 0.1.5 (2026-08-05)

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

## 0.1.4 (2026-08-03)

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

## 0.1.3 (2026-07-21)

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

## 0.1.2 (2026-06-30)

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

## 0.1.1 (2026-06-15)

### Features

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

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.

## 0.0.0

- Initial public SDK release with generated method manifest types, low-level JSON-RPC client, transports, high-level agent/run helpers, and fake app-server fixtures.
