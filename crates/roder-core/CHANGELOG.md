## 0.8.4 (2026-12-28)

### Fixes

#### Choose the image model from the menu, and update Gemini

Ctrl+P has a new "Image model" screen with every OpenAI and Google image model. Your choice is saved and applies to running threads, and Roder uses it unless you ask for another model. If the provider has no API key yet, you can paste one there.

- Google images now default to Nano Banana 3, with sizes up to 8K and transparent backgrounds. Nano Banana 2.1 and Nano Banana 2 Lite are new too.
- Gemini and Vertex AI add Gemini Helium (the new default), Neon, Carbon, Hydrogen, 3.6 Flash and 3.5 Flash-Lite. Gemini 3.5 Flash, 3.7 Flash, 3 Flash Preview and 3.1 Flash-Lite Preview are no longer listed.
- Each Gemini model offers only the thinking levels Google accepts, including `xhigh` where supported.
- Gemini's thinking is shown as it works, and thinking tokens count as output in usage.
- A blocked prompt or an error in the middle of a Gemini reply is reported instead of ending the turn silently.
- The Gemini API key is no longer part of the request URL.

## 0.8.3 (2026-12-28)

### Fixes

#### Generate images with GPT Image 2.6

OpenAI image generation now defaults to `gpt-image-2.6-flare`, and `gpt-image-2.6-sunburst` is available for detailed work and editing. The GPT Image 2.5 models stay selectable. The image tool no longer suggests the older `gpt-image-2` to agents.

## 0.8.2 (2026-12-28)

### Fixes

#### Inspect MCP calls in the terminal

Click an MCP call, or select it and press Enter, to see its arguments and result. Calls that Claude Code runs itself, such as Claude in Chrome, now report their real output and errors. They stay marked as running until the result arrives, and calls without arguments no longer look stuck.

## 0.8.1 (2026-12-27)

### Fixes

#### Let edits delete text, and keep output when a command times out

- `edit` and `multi_edit` accept an empty `new_string`, so agents can delete text. `write_file` can write
  an empty file, and other tools can take blank values. Roder used to reject these calls before they ran.
- When a local shell command times out, the agent now sees what it printed before the timeout.
- `roder exec` no longer sometimes crashes at the end of a run when its output has been closed.

## 0.8.0 (2026-12-27)

### Breaking Changes

#### Plan workflows with /workflow

Typing the word "workflow" in a prompt no longer opens the workflow planner or takes over Enter and Esc. Use `/workflow <task>` to draft a workflow. The `trigger_word_enabled` setting and `RODER_DYNAMIC_WORKFLOWS_TRIGGER_WORD` variable are gone.

## 0.7.13 (2026-12-24)

### Fixes

#### Make the runtime crates publishable to crates.io again

`roder-sandbox`, `roder-roadmap` and five other crates kept version 0.3.0 after moving to `roder-api` 0.5, so the 0.3.0 on crates.io did not work with current Roder crates. They are now 0.4.0. Every package README links to roder.sh.

## 0.7.12 (2026-12-23)

### Features

#### Use a 500K context window for Claude models

Claude models on Anthropic and Claude Code now work to a 500,000-token context window, the same as
GPT and Codex models. Before, Roder showed 1M, while Claude Code compacted at its own limit.

The setting in Settings > Context window now covers Claude too. Set it to 1000000 to use the full
window.

## 0.7.11 (2026-12-23)

### Features

#### Ask a side question while Roder works

`/side` opens a side chat about the current conversation, even while a turn is running. `/btw` does
the same. The side chat can read and search files but not change them. The main thread never sees
it, and Esc closes and deletes it.

## 0.7.10 (2026-12-22)

### Fixes

#### Ask a thread to do something on a schedule

Say "do this every 2 hours" or "check CI every weekday at 9" in a Roder Flash thread. Roder saves the schedule with the thread, runs it in the same conversation even with the window closed, and moves the thread to an **Automations** section in the sidebar. Pause or remove it from the thread's menu. The automations API also now opens its default store instead of failing on an unexpanded `~`.

## 0.7.9 (2026-12-22)

### Features

- `roder exec` now rejects unknown options, accepts `--effort`, `--service-tier` and `--verbosity`, adds piped input to a prompt given as an argument, and stops cleanly on SIGTERM or when its output is closed. `exec resume` honors `--model`, and `resume --last` stays in the current directory unless `--all` is given.

### Fixes

- Context estimates now count each image by its size instead of a flat 1,600 tokens, so compaction starts closer to the right time.

## 0.7.8 (2026-12-21)

### Fixes

#### Add Claude Opus 5.6 and Claude Sonnet 5.6

Claude Opus 5.6 and Claude Sonnet 5.6 are available through Anthropic, Claude Code, and OpenRouter. Auto routing and model fallback prefer them over their 5.5 versions. Direct Anthropic requests to Sonnet 5.5 and the 5.6 models no longer send the forced tool choice that those models reject.

## 0.7.7 (2026-12-19)

### Fixes

- Keep the active prompt and matched tool calls across local context compaction and restart. Cover the entire older history when summarizing, including when the summary request exceeds the model window.

## 0.7.6 (2026-12-15)

### Features

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

## 0.7.5 (2026-12-15)

### Fixes

- Offer Persistent reasoning for GPT-6.3 Astra in Roder and Flash, preserving server timing across tool calls.

## 0.7.4 (2026-12-14)

### Features

- Add opt-in durable turn preparation and dispatch through Roder's provider and remote tool runtime

### Fixes

- Show Chrome actions and the latest visible tab preview in Flash. Start Chrome in Control mode and respect the extension's site permissions.

## 0.7.3 (2026-12-14)

### Fixes

- Keep incoming messages in order while context compaction finishes instead of cancelling and restarting it for each new message.

## 0.7.2 (2026-12-14)

### Fixes

- Name new Flash conversations with concise task titles instead of clipped opening prompts. Update the sidebar and bookmarks in the background while preserving manual names.

## 0.7.1 (2026-12-14)

### Fixes

- Guide agents to inspect live app and Simulator windows with built-in computer use when enabled. Filter windows by app or title, keep window IDs inline on busy desktops, and report missing macOS permissions.

## 0.7.0 (2026-12-14)

### Breaking Changes

#### Reduce memory and background activity in Roder Flash

Flash and its persistent daemon share event payloads across readers and reserve less memory for idle threads. Idle tabs wake on input and server activity. Streaming still saves every event, while the searchable history index catches up in batches and before reads.

Rust callers that name the event subscription type should use `roder_api::events::EventReceiver`. Its `recv` and `try_recv` methods return owned envelopes. Read-only consumers can use `recv_shared`. The native window input sender now uses Tokio's unbounded channel. The app-server wire format is unchanged.

### Fixes

#### Manage saved conversations from the Flash thread menu

Right-click a thread to rename, pin, fork, copy, archive or delete it, or open its project folder in Finder or Terminal. Move a local Roder conversation to a different project while keeping its history and draft. To hide it from the current project, choose **Remove from project**. Search for **Restore thread** in **⌘K** to bring it back.

## 0.6.13 (2026-12-11)

### Fixes

- Include OpenAI and Google image providers in the base CLI. Require an explicit or configured provider instead of silently returning a transparent test pixel.

## 0.6.12 (2026-12-11)

### Fixes

#### Replace older Astra entries with GPT-6.3 Astra

Offer GPT-6.3 Astra in the built-in OpenAI, Codex, and OpenRouter model
catalogs in place of older Astra entries. Keep retired Astra routes out of
discovered and cached model lists. New CLI setups using OpenAI or Codex also
select GPT-6.3 Astra.

## 0.6.11 (2026-12-10)

### Fixes

- Start idle compaction one minute before estimated prompt-cache expiry

## 0.6.10 (2026-12-10)

### Features

#### Compact idle conversations before their prompt cache expires

Roder schedules one background compaction when the last request used more than 35% of the model's context window and the provider supplies a cache lifetime. Resuming work cancels the pending timer.

## 0.6.9 (2026-12-10)

### Features

- Add a native GPUI workspace with tabbed conversations and a persistent local app-server. Reattaching clients can recover outstanding questions and tool approvals.

## 0.6.8 (2026-12-10)

### Fixes

#### Remove the experimental Zerolang integration

Roder no longer ships the `roder zerolang` command, `zerolang_*` tools,
`zerolang` Cargo feature, or `zero-coder-edits` distribution profile. The
standalone Zero compiler and existing project files are unchanged.

## 0.6.7 (2026-12-09)

### Fixes

#### Keep one turn per thread when input races a finishing turn

`start_turn` now re-checks the thread under admission. It waits for a turn that has
already emitted its terminal event to tear down, then joins a turn that is still
running instead of starting a second concurrent turn. Late steers replayed after
a turn finishes go through the same path, so they join the turn the host just
started (with the host's model and settings) rather than spawning a parallel
turn on the finished turn's model.

## 0.6.6 (2026-12-09)

### Fixes

#### Report the context window size on native turn usage

Turn usage sums every model request in a turn, so clients sizing the context window from it
overcounted by the number of requests. The runtime now stamps each turn's usage with
`context_tokens`: the latest request's prompt plus output (or the summary size after native
compaction). Provider-reported `context_tokens`, such as Claude Code's, still take precedence.

## 0.6.5 (2026-12-09)

### Features

#### Add Claude Fable 5.2, task-aware Auto frontier routing, and provider fallback reliability fixes

- Add `claude-fable-5-2` (`anthropic`, `claude-code`) and `anthropic/claude-fable-5.2` (`openrouter`) to the model catalog, downgrade forced `tool_choice` to `auto` for Fable 5.2 in `roder-ext-anthropic`, and default `auto` baselines to `claude-fable-5-2` / `gpt-6.2-astra`.
- Add general-purpose task-domain affinity in `roder-ext-inference-router` (`general_engineering`, `scientific_and_mathematical`, `visual_and_spatial`, `cryptanalysis_and_low_level_security`) to select the strongest authenticated frontier model (`claude-fable-5-2` vs `gpt-6.2-astra`) for each workload.
- Raise the Claude Code CLI JSON stdout buffer ceiling to 64 MiB in `roder-ext-claude-code` so large tool responses and diffs never fail decoding at 1 MiB.
- Exclude an entire provider (rather than only a single model) on authentication/OAuth-expiry failures in `roder-core`, and append a continuation handoff message on mid-turn refusal/safety-interruption fallback so the fallback model completes the task end-to-end.

## 0.6.4 (2026-12-08)

### Features

#### Add zero-config Auto model mode with refusal fallback, Claude Code mid-turn vision, external MCP forwarding, and workspace index/event-stream fixes

- Add zero-config `auto` model mode (`--model auto`, `provider = "auto"`, `ModelSelectionMode::Auto` with `auto_frontier` routing) that ranks authenticated frontier models across providers and honors accurate read-only Codex/Claude auth detection.
- Add automatic mid-turn cross-provider fallback in `roder-core` on upstream safety interruptions, early policy refusals, and unrecoverable provider errors (pruning refused output tails and clamping reasoning effort cleanly to the fallback model).
- Enable `tool_result_image_input` on `ClaudeCodeEngine`, return `MCPContent::Image` blocks from the Roder SDK MCP server for image tool results, and allow `read_file` to return image attachments for PNG/JPEG/GIF/WebP files instead of failing UTF-8 decoding.
- Forward external MCP servers from `$RODER_CONFIG_DIR/mcp.json` and `<workspace>/.mcp.json` into `ClaudeCodeEngine` (Stdio, SSE, HTTP) and `roder-cli` (`roder-ext-mcp` streamable HTTP).
- Guard `roder-code-index` and `roder-search` against scanning `/` and virtual mounts (`/proc`, `/sys`, `/dev`, `/run`), and deduplicate `ToolExecution` `ItemStarted` / `ItemCompleted` notifications in `roder-app-server`.

### Fixes

#### Remove 1,024 tool-round ceiling, guard eval verification gate, and make `roder exec --json` streaming O(N)

- Allow turns in `roder-core` to continue without an upper round limit while tool calls succeed unless `reliability.max_model_calls_per_turn` or a turn deadline is explicitly configured.
- Skip `VerificationGateState` completion blocking when `verification_review` is absent from the active tool catalog so narrow `[tools].allowlist` configurations cannot deadlock eval turns.
- Emit incremental `delta` (omitting cumulative `text`) on `item.updated` events in `roder exec --json` and evict per-item buffers on `item/started` and `item/completed`, fixing O(N^2) JSONL log bloat and cross-round message concatenation on reused item IDs.

## 0.6.3 (2026-12-08)

### Fixes

#### Remind Roder to finish open todos before ending a turn

Continue with pending or in-progress todos instead of stopping at a next-step summary. Reminders are bounded when the checklist makes no progress, and active goals retain their normal continuation and stopping rules.

## 0.6.2 (2026-12-07)

### Fixes

#### Propagate per-thread workspace cwd and enable ToolSearch in Claude Code provider

Pass the active thread workspace directory through `RuntimeHints` so `roder-ext-claude-code` loads project `CLAUDE.md` and `.claude/rules` from the thread's repository, enable Claude Code `ToolSearch` so MCP tool schemas load on demand instead of eagerly on every turn, render clean transcript text instead of Rust `Debug` structs, and require prompt or workspace signal before suggesting entrypoint files.

## 0.6.1 (2026-12-05)

### Fixes

#### Recover native compaction from oversized tool history

Retry rejected OpenAI and Codex compaction with smaller tool outputs without
rewriting the stored transcript. Long turns can compact again when they refill
the context window.

## 0.6.0 (2026-11-30)

### Breaking Changes

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.5.8 (2026-11-29)

### Fixes

- Long-running turns no longer stop after 512 model calls by default. Set `reliability.max_model_calls_per_turn` to opt into a ceiling. Tool failure limits are unchanged.

## 0.5.7 (2026-11-29)

### Fixes

- Continue interrupted active goals when reopening a thread without reviving explicitly paused goals.
- Keep hosted search settings consistent between compaction and sampling on resumed threads.
- Enable proactive delegation in Agent Swarm mode independently of reasoning effort and guide workers toward coordinated, verified results.
- Avoid rejecting new input when the previous turn finishes during turn/start.

## 0.5.6 (2026-11-28)

### Fixes

#### Keep Claude Code narration separate from tool calls

Claude Code turns now save each text block as its own assistant message, in
order between the turn's tool calls. Previously every narration line was merged
into one final message after all tool calls, so clients showed one run-on
paragraph. Text that streams after a completed message now opens a new item in
live updates and in saved history.

## 0.5.5 (2026-11-28)

### Features

#### Accept ordinary subagent task names

`spawn_agent` accepts names such as `Code Review` and `review-code` and returns a stable canonical path for follow-up messages.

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

## 0.5.4 (2026-11-28)

### Features

#### Add a durable message board for collaborating agents

Agents can share posts in team channels, claim and hand off work, and receive notices through the existing team mailbox. Pending child replies stay available when the receiving turn is interrupted.

## 0.5.3 (2026-11-28)

### Fixes

#### Claude Code sessions get only the Roder tools they need

Claude Code sessions now receive one copy of each core tool, under Claude Code's native name (`Bash`, `Read`, `Edit` and so on). Previously each also came with a second copy under its Roder name (`shell`, `read_file`, `edit`...).

They also no longer receive:

- Roder's browser tools (`chrome_*`, `jev_*`, `browser_use_*`, `webwright.*`). Claude Code has its own browser through Claude-in-Chrome, and the system prompt's browser routing section is dropped with them.
- The `zerolang_*`, `design_*`, `knowledge_*` and `memory_*` tools.
- The Codex-style `exec_command`, `unified_exec` and `write_stdin`, and `apply_patch` when `edit` is also offered. In the `patch` edit mode `apply_patch` is the only editing tool, so it stays.
- The `echo` and `media_generate_video` test tools.

Every tool schema is sent with every request. This cuts Roder's tool list in a Claude Code session from 117 tools to 35, and the schema text from about 76K characters to about 22K.

The browser routing guidance moved from `roder-core` to `roder_api::browser_routing` so providers can remove it.

## 0.5.2 (2026-11-27)

### Fixes

#### Deliver input sent as a turn finishes instead of dropping it

Messages steered into a turn after its last model call, or queued prompts a
host sends right after `TurnCompleted` while the turn is still tearing down,
were accepted and then silently discarded. The runtime now carries such
unconsumed input into a follow-up turn (or into a newer turn already running
on the thread), ahead of any automatic goal continuation.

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

## 0.4.5 (2026-11-26)

### Features

#### Keep prompts durable and thread history responsive

Record accepted prompts before interruptible execution and coordinate thread-list writes across processes. Bound hosted WebSocket backlogs, omit credentials from runner errors, and renew expired MCP sessions on the next request. Page terminal history on resume and preserve line endings when applying local and remote patches.

## 0.4.4 (2026-11-06)

### Fixes

#### When resuming after Stop or a runtime restart, represent unanswered previous

tool calls as unknown errors in inference context. Preserve the original
transcript and completed results, and tell the model not to repeat those calls.

## 0.4.3 (2026-11-02)

### Fixes

#### Support native Chat Completions for custom inference providers

Custom endpoints can use Roder's native Rust Chat Completions transport with
`protocol = "chat_completions"`, including streaming answers and tool-call
round trips. Optional model IDs, deployed context-window limits, and tool-schema
allowlists make small-context endpoints easier to configure. Existing custom
Responses providers retain their defaults.

## 0.4.2 (2026-10-28)

### Fixes

#### Initialize discovery before agents use it

Build the tool and skill discovery catalog during CLI startup instead of waiting
for a discovery API request. Missing catalogs now return an actionable fallback,
and agents skip redundant discovery searches or retries when discovery is
unavailable. Catalog tools also honor the same config-directory precedence as
the catalog builder.

## 0.4.1 (2026-10-27)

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

### Features

#### Run collaboration agents in durable, owned Git worktrees

Add opt-in `workspace_isolation: "worktree"` to `spawn_agent`, persisting creator
and child ownership and routing child turns and coding tools to their isolated
checkout. Reuse owned worktrees on creation retries; refuse adoption or deletion
of external registered worktrees. Keep successful worktrees for review and use
non-force, path-confirmed cleanup with conservative rollback on failed starts.

#### Schedule shared reads safely around exclusive tools

Use one conservative execution classification for streamed reads and ordinary
tool batches. Keep mutations exclusive and ordered, retain remote workspace
fences, and require explicitly trusted MCP tools before accepting read-only
scheduling hints. Scheduling never bypasses policy or workspace authorization.

### Fixes

#### Retain prompts through admission and recover rejected steering safely

Gate queued input on pending starts, accepted receipts, unsettled settings, and
copy mode. Retain each request's exact prompt and attachments, recover a
definitively absent steer target once without clearing a newer turn, and preserve
unrelated queued inputs during manual retry. Ambiguous responses never trigger
an automatic resend. Scope queued/recoverable inputs to their original thread
and reconcile accepted receipts against persisted lifecycle evidence.
Keep the admission-time running lifecycle authoritative so a delayed task-start
event cannot overwrite a subsequent interrupt request.

#### Commit compaction only after completion and configure custom Responses capabilities

Failed or interrupted native compaction no longer installs an incomplete history
boundary. Retries preserve original context while reported usage remains billable.
The same transaction boundary applies to automatic compaction in ordinary turns,
retaining subsequent messages and eager tool-call results exactly once on replay
and restart.

Custom Responses providers can opt into V2 remote compaction and cap hosted search
at cached results with typed provider capabilities, without changing omitted defaults.

## 0.3.15 (2026-10-26)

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

## 0.3.14 (2026-10-26)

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

## 0.3.13 (2026-10-25)

### Features

#### Restore and close persistent ACP sessions

Support ACP load with history replay, resume without replay, and close with turn
drain and live resource release. Preserve persisted conversations and validate
their workspace when reconnecting. Add native thread/unload and cancel pending
permission callbacks during close.

## 0.3.12 (2026-10-25)

### Fixes

#### Preserve token usage across subagent rounds, failures, and interruptions

Configured task agents now accumulate the final usage snapshot from each
inference round instead of reporting only the last round. Runtime turns count
cumulative stream snapshots once and retain observed input, output, cache-read,
cache-write, and service-tier information when a provider fails, a stream ends
with an error, a deadline stops the turn, or the user interrupts execution.

Interrupted turns carry their known usage through persisted history, app-server
notifications, and usage analytics. Thread usage metadata is written before
terminal notifications, and repeated terminal handling cannot charge it twice.
Active-turn native compaction is included once in the same terminal accounting.
Usage that a provider never reports cannot be reconstructed.

## 0.3.11 (2026-10-23)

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

## 0.3.10 (2026-10-22)

### Features

#### Set inference service tiers per thread or turn

Accept `serviceTier` on `thread/start` and `turn/start`, and add
`thread/set_service_tier` to update or clear the persisted thread default.
Turn overrides take precedence over thread settings and provider config.
Thread read/list expose the persisted tier, and conversation forks inherit it.
Both SDKs expose creation defaults, per-turn overrides, and a thread setter.

## 0.3.9 (2026-10-17)

### Fixes

#### Avoid loading conversation history when switching models

Read and update thread model selection through the metadata-only store API
instead of loading and reconstructing the entire conversation. This avoids
history-sized work when switching models or resolving a thread's selection.

## 0.3.8 (2026-10-14)

### Fixes

#### Let providers judge request size and recognise OpenRouter context overflow

Responses requests are sent exactly as built: the 15 MB client-side budget (`RODER_RESPONSES_MAX_REQUEST_BYTES`) and its shedding of older tool images are removed, so history is never rewritten on the wire and the provider prompt cache stays valid. HTTP 413 maps to `RequestTooLarge`, and OpenRouter's over-long prompt error (HTTP 400 with only a "maximum context length" message) maps to `ContextWindowExceeded`, so the runtime compacts in response instead of failing the turn. The runtime now also recovers from a typed `RequestTooLarge` or `ContextWindowExceeded` failure whose message has no recognisable wording (for example an empty HTTP 413).

## 0.3.7 (2026-10-10)

### Features

#### Core stops advertising screenshots to engines that never receive them and routes browser tools

- Engines that cannot receive tool-result images get a request copy without the image plus one notice line. Screenshot-only tools are hidden from them, and prompt accounting charges them no image tokens. The stored transcript is unchanged.
- When two or more browser tool families (`jev_browse`, `chrome_*`, `browser_use_*`, `webwright.*`) are advertised, the developer instructions gain a Browser Tool Routing block that says which family to use for which job.

## 0.3.6 (2026-10-09)

### Features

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

## 0.3.5 (2026-10-08)

### Fixes

#### Report context size after routed compaction

Complete context assembly after the selected provider compacts the first
inference request, so clients receive the size of the compacted prompt.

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

## 0.3.4 (2026-10-07)

### Fixes

#### Align thread goals with Codex

Protect unfinished goals, support explicit model-requested pause, account in-flight
usage, enforce exhausted budgets, preserve stopped states when editing, and audit
completion and repeated blockers before ending autonomous goal work.
Automatic continuation preserves turn configuration and rechecks goal state
under turn admission to avoid racing a pause or user turn.
Conversation forks inherit the source goal snapshot after flushing usage.

#### Align autonomous goals with the selected Full Access permissions: suppress

ordinary extension approval requests in bypass mode, refresh permission guidance
across inference and compaction, and resolve permission-switch races without
widening restricted child permissions or overriding explicit policy denials.

## 0.3.3 (2026-10-04)

### Fixes

#### Recover hosted owner drain after unconfirmed lease release

Retain sealed owner confirmation state across errors, timeouts and cancellation.
Idle expired owners can prove local quiescence without restoring authority;
active execution and failed lifecycle persistence still block completion.

## 0.3.2 (2026-10-04)

### Fixes

#### Recover external-tool execution status from durable thread history after a host restart. Unresolved requests report an uncertain outcome and cannot be replayed or resolved by a replacement executor.

Persist external execution requests before delivery and resolution receipts before acknowledgement. Persistence failures prevent delivery or successful acknowledgement.

Flush JSONL event writes before append returns so immediate process exit cannot drop a delivered execution receipt.

## 0.3.1 (2026-10-03)

### Features

#### Add tenant-scoped runtime ownership leases with database-clock expiry and monotonic generations. Expired and superseded owners cannot renew or release a replacement owner. Fence session, checkpoint, event, and artifact writes within owner-locked transactions; unbound handles cannot write once ownership is enabled for a tenant. Add an optional monotonic runtime execution lease: reject turn/tool admission after loss, recheck after approval waits, and close hosted sockets instead of delivering stale-owner notifications. Add bounded host-backed renewal supervision that revokes authority and drains local work on loss or uncertainty. Already dispatched external actions still require host-level reconciliation after a crash.

Add one-hop authenticated owner forwarding and discard revoked cached runtimes so reconnects can resolve ownership again. Hosts must supply a trusted owner endpoint and shared replica authentication/policy.

Add idle owner sealing that waits for admitted turns, tool futures, and cleanup without cancellation, followed by bounded durable release. Hosts must stop new inbound work and only treat confirmed release as a handoff receipt.

Add replica pool drain admission and release polling. Preserve active-work recovery messages, reject new work, keep readiness separate from liveness, and retain failed release receipts. Count forwarded sockets so an empty local runtime pool cannot falsely report a fully drained replica.

Expose an optional, bounded same-port HTTP lifecycle handler for host-authenticated rollout commands. Update the hosted distribution to leave it disabled by default.

Drain forwarded sockets through an authenticated owner registration without consuming repeated user request-rate tokens. Preserve active browser results, release only idle owners, cancel registrations on rollback, and reconnect read-only subscriptions without retiring their owner.

Update dependent distributions and the TUI for the breaking hosted options, session-store configuration, and MySQL configuration module APIs.

### Fixes

- Preserve event history across runtime restarts and concurrent writers by allocating durable MySQL sequence numbers and deduplicating by event identity. Upgrade existing event tables without replacing stored payloads.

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

## 0.1.20 (2026-09-26)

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

## 0.1.19 (2026-09-26)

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

## 0.1.18 (2026-09-12)

### Features

- Add Codex-compatible local project hooks with lifecycle diagnostics and expandable TUI output.

### Fixes

#### Fix local hook denials, chaining, and session scope

- A `PreToolUse` deny with a blank or missing reason no longer falls open. The
  denial is the decision, not the prose; a bare `permissionDecision: "deny"`
  (and the legacy top-level `decision`) now blocks the call and supplies a
  stand-in reason for the transcript.
- Chained `PreToolUse` hooks each see the input as the previous hook left it.
  The payload was built once from the model's original arguments, so a second
  rewriting hook was handed stale input.
- `SessionStart` fires once per session instead of once per turn. It now hangs
  off `ThreadCreated` (`startup`) and `ThreadLoaded` (`resume`) rather than
  `TurnStarted`, which re-ran setup hooks on every user message.
- A tool call with no matching hook keeps the model's original `raw_arguments`
  string. Every call was being re-serialized from parsed JSON whether or not a
  hook ran.

#### Fire the `SessionStart` local hook once per session

`SessionStart` hung off `ThreadLoaded`, which is emitted on every read of a
thread from its store, so a single `roder exec` run executed its setup hooks
four times — including once after the turn had already stopped. The dispatch is
now claimed once per thread, whichever event opens the session.

#### Wake `wait_agent` on mailbox activity queued before it starts waiting

`wait_agent` checked `has_pending_turn_steers`, which only sees activity that
delivery already converted into a turn steer. A message queued while the
recipient's turn was not yet registered stayed in the mailbox undelivered, so
the waiter slept through it and returned only on timeout. It now also consults
the mailbox directly, and the lifecycle test removed for flaking is restored —
it passes 20 runs in a row.

#### Remove the flaky `wait_agent_observes_mailbox_activity_queued_before_subscription`

lifecycle test. It failed roughly one run in four because the wakeup it asserts
is genuinely racy, not because the test was written wrong — see the changeset
body for the underlying gap.

#### Tighten local hook output, matchers, and inert handlers

- `additionalContextLimit` is honoured instead of parsed and dropped, and output
  is trimmed to a byte budget on a char boundary. The cap counted chars, so
  multi-byte output reached four times its intended size.
- An unparseable `matcher` reports itself as a failed hook run rather than
  silently disabling its hook.
- `prompt` and `agent` handlers record as `skipped`, not `success`, and can no
  longer be read as a permission decision.
- `hooks.json` is parsed once per file version rather than on every dispatch,
  keyed on modified time and length.

## 0.1.17 (2026-08-06)

### Fixes

#### Fix DeepSeek thinking mode reasoning in Ctrl+P and tool rollouts

DeepSeek models advertise real thinking efforts again, stream
`reasoning_content`, send the DeepSeek `thinking` toggle, and pass CoT back on
tool-call turns.

## 0.1.16 (2026-08-05)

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

## 0.1.15 (2026-08-04)

### Fixes

#### Recover from Grok prompt-length overflows and advertise xhigh

Detect xAI/Grok `maximum prompt length` (and related context-overflow) errors as
context-limit failures, then force-compact and retry the live turn in place
(with a second attempt that strips the last bulky item). Compaction summary
inference shrinks its head and falls back to deterministic summaries when the
summary request itself overflows. Grok reasoning catalogs now include `xhigh`.

## 0.1.14 (2026-08-03)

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

## 0.1.13 (2026-07-23)

### Features

#### Parallel search + extract web tools

Fix Parallel.ai Search against the current V1 API (`advanced_settings` for
max_results/domain filters), add `parallel_extract` for URL markdown extraction,
auto-install Parallel tools when it is the selected web_search provider, and
inject short Parallel web-access instructions into the developer prompt when
those tools are available.

## 0.1.12 (2026-07-21)

### Fixes

#### Honor explicit turn deadlines in interactive runtimes

Apply a configured wall-clock turn deadline to interactive profiles while preserving the unbounded default when no deadline is configured.

## 0.1.11 (2026-07-21)

### Fixes

#### Add provider-authoritative remote workspace execution leases

Allow remote runner providers to fence a complete multi-step workspace tool
execution across runtimes or replicas. Roder now bounds lease acquisition,
stops execution if the provider loses the fence, releases it on every normal
tool outcome, and refreshes command deadlines after waiting for the fence.

#### Serialize shared remote runner tools and refresh their deadlines

Prevent concurrent agent threads attached to the same remote runner session from interleaving multi-step workspace tool operations. Recompute the tool deadline after lazy runner provisioning and the shared-session queue so command leases use the time that actually remains.

## 0.1.10 (2026-07-21)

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

#### Read lifecycle state without loading full threads

Thread stores can now load persisted extension state directly. Lifecycle-only
reads use that seam, so metadata-only thread reads do not need to project a
full event, turn, and item snapshot.

## 0.1.9 (2026-07-21)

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

### Fixes

#### Fix provider compaction thrashing and show token/duration summaries

Persist OpenAI/Codex compaction items as soon as the stream emits them so a
later SSE decode failure cannot drop the boundary and re-compact every round.
Surface before/after estimated tokens and elapsed time in the TUI and
app-server item stream.

#### Honor provider compaction boundaries

Drop pre-compaction history after OpenAI server-side compaction items so long sessions no longer re-send and re-compact the full window every request. Treat provider compaction as a local transcript boundary, and map Anthropic local context summaries correctly when the emergency client path runs.

#### Clarify subagent role selection and native full-history labels

Model-facing subagent tools now advertise configured roles, reject lane names
used as roles before fanout, and report lane/tool incompatibilities before a
child agent runs. Native `spawn_agent` full-history forks now accept their
advisory `agent_type` label while continuing to reject model, provider, and
reasoning overrides.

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

## 0.1.7 (2026-07-09)

### Features

#### Add GPT-5.6 Codex models and Ultra mode

Expose GPT-5.6 Sol, Terra, and Luna plus GPT-5.4 in the OpenAI and Codex
catalogs, with the current context windows, defaults, and reasoning-effort
menus. Make Sol the default Codex model.

Keep Ultra as a first-class Roder effort for Sol and Terra while mapping it to
the provider's `max` wire effort. Ultra enables proactive, bounded multi-agent
delegation; lower Sol and Terra efforts remain explicit-request-only.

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

#### Live agent_swarm progress events

Emit an `AgentSwarmProgress` `RoderEvent` each time a swarm child resolves,
carrying a running `completed/failed/aborted/total` snapshot (roadmap 104,
Task 1 follow-up). This lets a client render a live "N/total done" tick between
`AgentSwarmStarted` and `AgentSwarmCompleted` instead of only the final result.
The scheduler reports incremental progress through a new
`AgentSwarmProgressObserver`; the `agent_swarm` tool bridges it onto a runtime
`AgentSwarmProgressSink` supplied on the tool-execution context, which the
runtime backs with the event bus (and thread-event persistence). Children do
not publish progress; only the lead swarm does.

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

#### Agent-swarm lifecycle events on the event bus

Emit `AgentSwarmStarted` (with the child count) and `AgentSwarmCompleted` (with
completed/failed/aborted counts) `RoderEvent`s when the `agent_swarm` tool runs,
so any app-server/SDK/TUI client can observe a swarm as a whole rather than only
the per-child `Subagent*` traces (roadmap 104, Task 1). The runtime emits these
around tool routing; existing notification mappers fall through their catch-all
arms, so no client breaks.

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

### Fixes

#### Enforce agent_swarm as the only tool call in a response

The core turn loop now denies any model response that mixes `agent_swarm` with
other tool calls, or issues multiple `agent_swarm` calls at once (roadmap 104,
Task 2). Each call in the offending batch gets an error tool result with
actionable retry text, so the model re-issues `agent_swarm` by itself and every
`tool_call_id` still receives a response (keeping chat-completions transcripts
valid). Adds `roder_api::subagents::agent_swarm_batch_violation` and the shared
`AGENT_SWARM_TOOL_NAME` constant.

## 0.1.3 (2026-06-22)

### Fixes

- Stabilize Roder startup, streaming responses, and provider behavior

#### Interleave in-stream reasoning/text with tool calls in the transcript

Providers like `claude-code` run their entire tool loop inside a single
`stream_turn`, streaming many assistant messages, thinking blocks, and tool
calls before the turn completes. The turn loop previously coalesced every
reasoning/text chunk into one trailing `ReasoningSummary` + `AssistantMessage`
that was persisted only after all the in-stream tool calls (which the runtime
tool executor persists in real time). The result was a transcript where every
tool row appeared first and all the per-step thinking/narration collapsed into a
single block at the end, so the activity between tool calls looked missing.

The runtime now keeps a shared per-turn buffer of the reasoning + final-answer
text streamed so far. `RuntimeTurnToolExecutor::execute` flushes that buffer as
discrete `ReasoningSummary` + `AssistantMessage` items immediately before it
persists each in-stream tool call, and the turn-end persistence writes only the
remaining (post-last-tool) content. The persisted order is now
`reasoning -> text -> tool -> reasoning -> text -> tool -> ... -> final answer`.
This is gated to providers that execute tools in-stream (currently
`claude-code`); all other providers are unchanged.

#### Increase the runtime event-bus capacity so heavy turns stop dropping rows

The runtime broadcasts every event (including a per-delta `InferenceEventReceived`
firehose) through a single broadcast ring buffer. The TUI drains it on its render
loop, which during an active turn only wakes at the ~6 FPS status-animation
cadence — backend events do not wake the input poll, so up to ~166ms of events
buffer between drains. A reasoning-high provider that runs its whole tool loop in
one turn (e.g. `claude-code`) bursts far more than 1024 events into that window,
overflowing the ring and silently dropping tool/thinking rows from the live view.

The bus capacity is raised from 1024 to 16384 (`EVENT_BUS_CAPACITY`), giving ~16x
headroom across streaming bursts and brief render stalls. The existing `Lagged`
handling and stuck-turn watchdog still cover any pathological overflow, so the UI
can never hang even if the buffer is exhausted.

#### Kimi Code OAuth chat requests omit unsupported OpenAI-compat fields

OAuth turns on `api.kimi.com/coding/v1` no longer send `stream_options` or
`parallel_tool_calls`, which caused 400 responses on the managed Kimi Code API.
Adds configurable flags on the shared chat-completions helper and gates
`should_compact_transcript` to test builds only.

## 0.1.2 (2026-06-16)

### Fixes

- Improve context compaction across phases 2–4: prune old tool outputs before full compaction, add LLM state-snapshot summarization with verify/reject, hysteresis coalescing, `/compact` via `thread/compact`, `context.compaction_skipped` metrics, and a Grok-style loop regression fixture. Phase 1 fixes remain: compaction boundary on load, once-per-turn guard, ProviderMetadata exclusion from token estimates, and suffix retention from the last user message.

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

### Fixes

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.
