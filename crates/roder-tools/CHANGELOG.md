## 0.4.6 (2026-12-27)

### Fixes

#### Let edits delete text, and keep output when a command times out

- `edit` and `multi_edit` accept an empty `new_string`, so agents can delete text. `write_file` can write
  an empty file, and other tools can take blank values. Roder used to reject these calls before they ran.
- When a local shell command times out, the agent now sees what it printed before the timeout.
- `roder exec` no longer sometimes crashes at the end of a run when its output has been closed.

## 0.4.5 (2026-12-24)

### Fixes

#### Make the runtime crates publishable to crates.io again

`roder-sandbox`, `roder-roadmap` and five other crates kept version 0.3.0 after moving to `roder-api` 0.5, so the 0.3.0 on crates.io did not work with current Roder crates. They are now 0.4.0. Every package README links to roder.sh.

## 0.4.4 (2026-12-22)

### Features

#### Play videos in the terminal

Ask Roder to show you a video and it plays in the transcript, with Play, Pause and Open buttons.
Playback is silent, needs ffmpeg, and works in Rex, Ghostty and Kitty. `view_image` now accepts
MP4, MOV, WebM, MKV and AVI files and gives the agent a contact sheet of frames.

Choosing a web search provider that is not available no longer stops Roder from starting. Web
search is turned off with a warning instead. Resumed threads no longer show raw image data in tool
rows.

## 0.4.3 (2026-12-22)

### Fixes

- File tools refuse named pipes, devices and files over 512 MB instead of hanging or exhausting memory.

## 0.4.2 (2026-12-22)

### Fixes

- Keep accented characters and emoji intact in command output that arrives in several pieces.

## 0.4.1 (2026-12-19)

### Fixes

- Keep Flash follow-ups and attachments until their turns finish successfully. Pause for review after failures, group repeated errors, and show stepped questions with custom answers above the composer. Support Boat terminals and simplify image and change previews.

## 0.4.0 (2026-12-10)

### Breaking Changes

#### Remove Design Mode from Roder

The `design/*` app-server methods and notifications, `design_*` agent tools,
and `design` Cargo feature are no longer available. Existing user design
documents are left on disk.

## 0.3.8 (2026-12-08)

### Features

#### Add zero-config Auto model mode with refusal fallback, Claude Code mid-turn vision, external MCP forwarding, and workspace index/event-stream fixes

- Add zero-config `auto` model mode (`--model auto`, `provider = "auto"`, `ModelSelectionMode::Auto` with `auto_frontier` routing) that ranks authenticated frontier models across providers and honors accurate read-only Codex/Claude auth detection.
- Add automatic mid-turn cross-provider fallback in `roder-core` on upstream safety interruptions, early policy refusals, and unrecoverable provider errors (pruning refused output tails and clamping reasoning effort cleanly to the fallback model).
- Enable `tool_result_image_input` on `ClaudeCodeEngine`, return `MCPContent::Image` blocks from the Roder SDK MCP server for image tool results, and allow `read_file` to return image attachments for PNG/JPEG/GIF/WebP files instead of failing UTF-8 decoding.
- Forward external MCP servers from `$RODER_CONFIG_DIR/mcp.json` and `<workspace>/.mcp.json` into `ClaudeCodeEngine` (Stdio, SSE, HTTP) and `roder-cli` (`roder-ext-mcp` streamable HTTP).
- Guard `roder-code-index` and `roder-search` against scanning `/` and virtual mounts (`/proc`, `/sys`, `/dev`, `/run`), and deduplicate `ToolExecution` `ItemStarted` / `ItemCompleted` notifications in `roder-app-server`.

## 0.3.7 (2026-11-30)

### Features

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.3.6 (2026-11-30)

### Fixes

#### Speed up apply_patch on large files and patches

Match against borrowed lines, copy unchanged spans directly to the result, and avoid allocating temporary strings for Unicode punctuation matching. Parse complete patch payloads without buffering lines or cloning streaming previews. Patch matching and line-ending behavior are unchanged.

Build only the diff rows shown by the tool, while retaining full rollback patches. Avoid constructing throwaway file contents during preflight, copying file contents in successful moves, and redundant filesystem lookups during path validation.

## 0.3.5 (2026-11-28)

### Features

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

## 0.3.4 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

## 0.3.3 (2026-11-26)

### Fixes

#### Keep prompts durable and thread history responsive

Record accepted prompts before interruptible execution and coordinate thread-list writes across processes. Bound hosted WebSocket backlogs, omit credentials from runner errors, and renew expired MCP sessions on the next request. Page terminal history on resume and preserve line endings when applying local and remote patches.

## 0.3.2 (2026-11-06)

### Fixes

#### Clean up active Unix exec commands when the runtime shuts down

Keep ownership of detached command groups in their wait tasks so graceful app-server shutdown on macOS and Linux kills unfinished commands and their descendants. Commands that already finished normally retain any background processes they started. Windows gains direct-child cleanup on drop; descendant cleanup is not guaranteed there.

## 0.3.1 (2026-10-28)

### Fixes

#### Initialize discovery before agents use it

Build the tool and skill discovery catalog during CLI startup instead of waiting
for a discovery API request. Missing catalogs now return an actionable fallback,
and agents skip redundant discovery searches or retries when discovery is
unavailable. Catalog tools also honor the same config-directory precedence as
the catalog builder.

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

#### Schedule shared reads safely around exclusive tools

Use one conservative execution classification for streamed reads and ordinary
tool batches. Keep mutations exclusive and ordered, retain remote workspace
fences, and require explicitly trusted MCP tools before accepting read-only
scheduling hints. Scheduling never bypasses policy or workspace authorization.

## 0.2.4 (2026-10-23)

### Fixes

#### Restore reliable Cursor native tool execution

Preserve structured, policy-approved results across provider-native tool loops.
Cursor reads, searches, listings, writes, deletes, and shell replies now use the
runtime executor's output and failures. Add current client-side MCP dispatch,
default runtime tool discovery and MCP state replies, explicit unsupported-call
errors, official turn-end usage, and reliable stream
failure and heartbeat cleanup.

Persist native checkpoints and KV blobs to preserve thread continuity. Serve KV
GETs, prefetch restored blobs, and import Roder history explicitly for new Cursor
conversations and compaction summaries. Use the same bidirectional transport for
text-only API calls and tool-enabled turns.

## 0.2.3 (2026-10-10)

### Fixes

#### Harden tool process groups and the tmux environment handoff

Follow-up to the TUI suspend fix.

- On unix, a `shell` command that times out or is cancelled, and an
  `exec_command` session that times out, now has its whole process group
  killed. Tool children run in their own session, so killing only the shell left
  everything it had started running. A command that finishes by itself leaves
  its background processes alone, unless they keep its output pipes open, in
  which case the command is still waiting and the timeout applies.
- Inside tmux, the launching environment is now handed to the respawned roder
  through a private `0600` file that a small `sh` wrapper sources and deletes,
  instead of `respawn-pane -e` arguments that any local user could read from the
  process list. Non-UTF-8 values are preserved, and a failed respawn no longer
  stops the TUI from starting.
- Removes an unused import from the OpenRouter catalog module.

## 0.2.2 (2026-10-10)

### Fixes

#### Run shell and exec tool subprocesses in their own session

Tool subprocesses inherited roder's controlling terminal. An interactive
shell started by a tool (for example `zsh -ic '...'`) took over the terminal's
foreground process group, so roder's next read from the keyboard stopped the
whole TUI with SIGTTIN and the session appeared suspended and then died.
`shell`, `exec_command`, and `write_stdin` sessions now call `setsid`, so those
commands have no controlling terminal and cannot steal the TUI's.

## 0.2.1 (2026-10-07)

### Fixes

#### Align thread goals with Codex

Protect unfinished goals, support explicit model-requested pause, account in-flight
usage, enforce exhausted budgets, preserve stopped states when editing, and audit
completion and repeated blockers before ending autonomous goal work.
Automatic continuation preserves turn configuration and rechecks goal state
under turn admission to avoid racing a pause or user turn.
Conversation forks inherit the source goal snapshot after flushing usage.

## 0.2.0 (2026-09-26)

### Breaking Changes

#### Release the Responses loop and Codex patch parity improvements as Roder 0.2, including dependent crates built against the new shared API. Isolate config-dependent tests from process environment and saved authentication. Update shell-include coverage to the current Plan process policy.

Breaking change: apply_patch accepts only the canonical patch argument and Codex patch syntax. Crate consumers must rebuild against the new shared API versions.

### Features

#### Align apply_patch parsing, ordered line matching, custom-tool grammar, model routing, and streamed input with Codex. Use one canonical patch argument and Codex patch syntax for local and remote tools. Fix split UTF-8 SSE decoding, terminal completion, client tool-search continuation contracts and exhaustion, replay, pooled HTTP transport, and Retry-After handling. Retry transient sampling failures across runtime profiles, stop on terminal completion, reject silent EOF, preempt sampling on steering, and emit terminal failures once.

Persist completed messages, reasoning, search exchanges and tool effects during sampling. Execute opted-in reads eagerly through normal policy and authorization checks. Add task-scoped WebSocket pooling with verified delta continuation, interruption invalidation and HTTP fallback. Add provider-native, task-aware compaction, complete opaque-window replay, request byte/image guards, failure identifiers, streamed proposed patch progress, actual filesystem diffs and uncertainty-aware partial outcomes and rollback.

Require canonical completion from mock tool responses and keep sampling steering separate from turn cancellation, including immediate-interrupt races. Keep manual compaction and new input atomic for its target task. Prevent concurrent eager reads from deadlocking streamed item persistence. Default new evaluation runs to GPT-6-luna.

## 0.1.6 (2026-08-06)

### Fixes

#### Expand Codex-style `user://` tool paths to `$HOME`

File lookup tools resolve skill-style `user://...` paths against the home
directory and `workspace://...` against the workspace root, so agents can open
canonical skill paths instead of treating the scheme as a literal relative path.

## 0.1.5 (2026-07-21)

### Fixes

#### Keep remote exec timeout semantics honest

Normalize remote one-shot commands to a finite ten-minute maximum before the
provider request is built, so the local outer timeout, runner lease, and tool
result metadata all report and enforce the same bound during multi-hour turns.

## 0.1.4 (2026-07-21)

### Features

#### Lazily initialize per-thread remote runners and support one-shot exec

Runner-bound threads now create or resume their remote session only when an
approved native workspace tool first executes. Concurrent first tool calls
share one initialization, the live session is reused across later tools and
turns, and its state is persisted before the first tool runs so a new process
can rejoin it. Text-only and host-executed MCP turns do not wake a runner, and
failed initialization remains retryable without falling back to local tools.

`exec_command` now runs non-interactive one-shot commands through a remote
runner with remote working-directory scoping, shell/login handling, deadlines,
timeouts, output truncation, and the existing Codex-shaped result payload.
Remote TTY and stdin-continuation requests fail clearly instead of executing
on the host. Hosted runtimes can also disable local workspaces completely, so
a missing or malformed runner binding fails closed before any native workspace
tool can touch the host filesystem.

### Fixes

#### Bound and cancel detached remote commands

Remote command requests can now carry a wall-clock process lease. Remote shell
and exec tools request provider cancellation when they time out or are dropped
by turn interruption instead of allowing detached work to continue.

The Blaxel runner starts every command as a uniquely named process with a
finite server-side keep-alive timeout, polls the process API for commands that
run beyond the synchronous 60-second window, advertises cancellation, and
force-kills the process group when Roder cancels the command.

## 0.1.3 (2026-07-21)

### Features

#### `unified_exec` tool for Codex tool-shape parity

Adds `unified_exec`, a single-tool wrapper over the same `ExecSessionManager`
that already backs `exec_command`/`write_stdin`, matching Codex's persistent
PTY tool shape that gpt-5.5 was RL-trained on: `{ input, session_id?,
timeout_ms? }`. Omitting `session_id` starts a new session running `input` as
a shell command; passing one writes `input` to that session's stdin. Both
cases return output collected up to `timeout_ms` (default 1000ms) plus the
session ID if the command is still running — `timeout_ms` bounds the wait for
output, it does not kill the process. `session_id` is accepted and returned as
a string, matching Codex's wire shape, and a plain integer is still accepted
on input. `exec_command` and `write_stdin` stay registered and unchanged; all
three tools share the same session pool, so a session started by one can be
driven by another.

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

#### Allow create_goal after a completed goal

`create_goal` only fails while an active goal is in progress. Completed, blocked, paused, or limited goals can be replaced so resumed sessions can start the next objective.

## 0.1.2 (2026-06-26)

### Fixes

#### Allow glob to search absolute paths outside the workspace

Match `glob` behavior with the other file search tools by allowing absolute patterns to search directly when filesystem access is unrestricted, while preserving workspace-only scoping when configured.

## 0.1.1 (2026-06-15)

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

#### Make grep and glob tools reliable for agents

Transcript analysis showed 44% of grep calls and 46% of glob calls returned empty results, mostly from the tool contract fighting model conventions. This change:

- treats grep queries as regex by default (models habitually send `a|b` patterns without setting `regex: true`, which previously matched nothing as a literal), with a clear error and literal-mode hint for invalid patterns
- replaces empty zero-match output with an explanation of what was searched (mode, case, scope, engine, file counts) plus remedial hints
- backs glob with globset, adding `{a,b}`, `[..]` and proper `**` support, and resolves absolute or `~` patterns inside the workspace instead of silently matching nothing; patterns outside the workspace now error clearly
- searches explicitly scoped ignored directories (node_modules, dist, gitignored paths) by relaxing ancestor ignore rules when the caller names such a path directly
- passes the canonicalized search path to the engine so `~`, symlink, and case differences no longer silently drop every indexed match
- invalidates the cached search index after shell and exec commands so files they create are found by the next grep
