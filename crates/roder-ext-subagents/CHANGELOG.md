## 0.3.5 (2026-12-28)

### Fixes

#### Inspect MCP calls in the terminal

Click an MCP call, or select it and press Enter, to see its arguments and result. Calls that Claude Code runs itself, such as Claude in Chrome, now report their real output and errors. They stay marked as running until the result arrives, and calls without arguments no longer look stuck.

## 0.3.4 (2026-12-15)

### Fixes

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

## 0.3.3 (2026-12-08)

### Fixes

#### Improve Responses/Codex fidelity, prompt cache isolation, and stdio throughput

- Add `TokenUsage::reasoning_tokens` (`output_tokens_details.reasoning_tokens`) and `RuntimeHints::prompt_cache_retention` to `roder-api` and wire them through `roder-ext-openai-responses` and `roder-ext-codex-backend`.
- Default OpenAI Responses function tools to `"strict": false`, map `ToolChoice::Any` to `"required"`, ensure `include: ["reasoning.encrypted_content"]`, propagate `prompt_cache_key` across subagents and `OpenAiDialect` (`thread_id` fallback), normalize Codex/GPT-6.2+ `stream_turn` instructions to leading `developer` messages, and add Codex HTTP `zstd` request compression, `session_id`, and sticky `x-codex-turn-state` capture/replay.
- Support `"response.done"` and graceful `"response.incomplete"` (`max_output_tokens` -> `Completed { stop_reason: Some("max_tokens") }`) in `roder-ext-openai-responses`, separate header timeout (`RODER_RESPONSES_HEADER_TIMEOUT_MS`) from SSE idle timeout, tune `roder-http-kit` pooled clients (`pool_max_idle_per_host(32)`, `tcp_nodelay(true)`), and coalesce stdio NDJSON stdout in `roder-cli`.

## 0.3.2 (2026-11-30)

### Fixes

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.3.1 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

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

## 0.2.1 (2026-10-25)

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

## 0.2.0 (2026-09-26)

### Breaking Changes

#### Release the Responses loop and Codex patch parity improvements as Roder 0.2, including dependent crates built against the new shared API. Isolate config-dependent tests from process environment and saved authentication. Update shell-include coverage to the current Plan process policy.

Breaking change: apply_patch accepts only the canonical patch argument and Codex patch syntax. Crate consumers must rebuild against the new shared API versions.

### Fixes

#### Align apply_patch parsing, ordered line matching, custom-tool grammar, model routing, and streamed input with Codex. Use one canonical patch argument and Codex patch syntax for local and remote tools. Fix split UTF-8 SSE decoding, terminal completion, client tool-search continuation contracts and exhaustion, replay, pooled HTTP transport, and Retry-After handling. Retry transient sampling failures across runtime profiles, stop on terminal completion, reject silent EOF, preempt sampling on steering, and emit terminal failures once.

Persist completed messages, reasoning, search exchanges and tool effects during sampling. Execute opted-in reads eagerly through normal policy and authorization checks. Add task-scoped WebSocket pooling with verified delta continuation, interruption invalidation and HTTP fallback. Add provider-native, task-aware compaction, complete opaque-window replay, request byte/image guards, failure identifiers, streamed proposed patch progress, actual filesystem diffs and uncertainty-aware partial outcomes and rollback.

Require canonical completion from mock tool responses and keep sampling steering separate from turn cancellation, including immediate-interrupt races. Keep manual compaction and new input atomic for its target task. Prevent concurrent eager reads from deadlocking streamed item persistence. Default new evaluation runs to GPT-6-luna.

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

## 0.1.4 (2026-07-21)

### Fixes

#### Clarify subagent role selection and native full-history labels

Model-facing subagent tools now advertise configured roles, reject lane names
used as roles before fanout, and report lane/tool incompatibilities before a
child agent runs. Native `spawn_agent` full-history forks now accept their
advisory `agent_type` label while continuing to reject model, provider, and
reasoning overrides.

## 0.1.3 (2026-06-26)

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

### Fixes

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

## 0.1.2 (2026-06-26)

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

#### Subagent and swarm children inherit the parent workspace

Subagent (`task`) and agent-swarm children built their tool-execution context
with no handles, so any child file/shell/search tool failed with "workspace
handle is not available" and the child could not do real work. Children now
inherit the lead turn's workspace, remote workspace, process runner, and
context-artifact handles via the new `SubagentDispatcher::dispatch_with_context`
(the parent goal controller and trace sink are intentionally not inherited).
Each child still runs on its own child thread/turn id, so it operates on the
same repository as an independent agent rather than being confused with the
main-line thread.

### Fixes

#### Enforce agent_swarm as the only tool call in a response

The core turn loop now denies any model response that mixes `agent_swarm` with
other tool calls, or issues multiple `agent_swarm` calls at once (roadmap 104,
Task 2). Each call in the offending batch gets an error tool result with
actionable retry text, so the model re-issues `agent_swarm` by itself and every
`tool_call_id` still receives a response (keeping chat-completions transcripts
valid). Adds `roder_api::subagents::agent_swarm_batch_violation` and the shared
`AGENT_SWARM_TOOL_NAME` constant.

#### Deterministic agent_swarm parallelism evidence

Add a barrier-based scheduler test proving independent swarm children run in
parallel during the normal launch ramp (roadmap 104, Task 6). Four children must
be simultaneously active to clear a 4-way barrier, giving flake-free offline
evidence that the swarm reduces wall-clock time versus serial execution.

## 0.1.1 (2026-06-15)

### Fixes

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.
