# Roder App-Server API

This document is the canonical integrator-facing reference for the Roder
app-server API. It describes the JSON-RPC methods implemented by
`crates/roder-app-server`, the shared wire DTOs in `crates/roder-protocol`, and
the notification stream emitted to app, TUI, SDK, or sibling clients.

> Maintenance note: update this document with the `roder-app-server-docs` skill
> whenever app-server methods, request/response types, events, auth/config
> behavior, provider/model behavior, or thread semantics change.

## Overview

The app-server is a JSON-RPC 2.0 control plane for Roder runtime state. Clients
use it to:

- initialize against the current runtime, provider, model, workspace, and
  settings.
- create or resume threads.
- start, steer, interrupt, and observe turns.
- list/select providers, models, runners, tools, agents, commands, skills,
  memories, media artifacts, workflow imports, plan reviews, hunks,
  automations, eval reports, inference routing diagnostics, retrieval
  diagnostics, search indexes, code indexes, and background tasks.
- receive notifications for turn lifecycle, streamed assistant output, tool
  lifecycle, teams, workflow imports, media, memory, plan review, hunk,
  discovery, retrieval, skill, search-index, code-index, and automation events.

The source of truth for method registration is
`AppServer::handle_request` in `crates/roder-app-server/src/server.rs`.
The versioned public method manifest is checked in at
`schemas/app-server/roder-app-server.v1.json`; the JSON Schema wrapper is
`schemas/app-server/methods.schema.json`. SDK generators and integrators should
prefer those files over scraping this prose.

For agent filesystem isolation, durable fork ownership, and safe cleanup, see
[Owned agent worktrees](agent-worktrees.md). External registered Git worktrees
are discoverable but are not implicitly adopted or eligible for Roder cleanup.

## Transport

All methods use JSON-RPC 2.0 request/response envelopes:

```json
{
  "jsonrpc": "2.0",
  "id": "request-id",
  "method": "thread/start",
  "params": {}
}
```

Responses echo the request `id` and contain either `result` or `error`:

```json
{
  "jsonrpc": "2.0",
  "id": "request-id",
  "result": {}
}
```

Local clients can call the in-process `LocalAppClient`. Remote mode exposes the
same JSON-RPC method surface over an authenticated WebSocket; see
`docs/app-server/remote.md` for startup flags, bearer-token headers,
subprotocol auth, pairing URLs, and remote security assumptions.

Notifications are JSON-RPC notification envelopes with no `id`:

```json
{
  "jsonrpc": "2.0",
  "method": "turn/started",
  "params": {}
}
```

## Authentication and Credentials

Most app-server methods run with the local Roder process authority. There is no
per-request app-server auth layer for in-process clients.

Remote WebSocket mode requires a bearer token during the WebSocket handshake.
Clients send either:

```text
Authorization: Bearer <token>
```

or, for browser-constrained clients:

```text
Sec-WebSocket-Protocol: roder.remote.v1, bearer.<token>
```

Provider auth is provider-specific:

- `auth/codex/login`, `auth/codex/status`, and `auth/codex/logout` manage the
  Codex OAuth token store through `roder-codex-auth`.
- `providers/list` reports each provider's `authType`, `authLabel`,
  `authenticated`, and optional `authDetail`.
- API-key providers rely on environment/config outside this app-server method
  surface.

Config persistence is opt-in on the `AppServer` instance. When enabled,
`providers/select`, Manual `model/select`, `settings/set_web_search`,
`settings/set_image_model`,
`settings/set_shell`, `settings/set_default_mode`,
`settings/set_model_context_window`, and
`settings/set_file_backed_dynamic_context` write the selected defaults to
`~/.roder/config.toml`. Auto `model/select` is process-local selection state
backed by configured routing; it does not persist a fake provider or model id.

## Core Concepts

`thread` is the persisted runtime container and the top-level client-visible
thread object. It is shaped as:

```json
{
  "id": "thread-123",
  "preview": "Untitled thread",
  "modelProvider": "openai",
  "createdAt": 1770000000,
  "updatedAt": 1770000100,
  "status": { "type": "idle", "activeFlags": [] },
  "workspaceId": "ws_abc123",
  "rootId": "root_abc123",
  "cwd": "/Users/pz/w/roder",
  "name": "optional title",
  "turns": []
}
```

`workspace` is a named project container owned by the app-server. A workspace
has one or more admitted filesystem roots:

```json
{
  "id": "ws_abc123",
  "name": "roder",
  "roots": [
    { "id": "root_abc123", "path": "/Users/pz/w/roder", "name": "roder" }
  ],
  "defaultRootId": "root_abc123",
  "updatedAt": 1770000100
}
```

`root` is an absolute existing directory registered in a workspace. The server
canonicalizes roots, collapses duplicate root paths within a workspace, and
generates stable ids from canonical paths. Roots are plain `{ id, path, name }`;
capabilities such as VCS provider or package manager are discovered separately.

`cwd` is the execution directory for a thread. `thread/start` derives it from
the selected root by default. If a client supplies an explicit `cwd`, it must be
the selected root or a child path of that root.

`turn` is one model interaction within a thread:

```json
{
  "id": "turn-123",
  "items": [],
  "itemsView": "default",
  "status": "inProgress",
  "startedAt": 1770000000
}
```

`item` is a typed visible row or event within a turn. Public item `type` values
are `userMessage`, `agentMessage`, `reasoning`, `toolExecution`,
`routingDecision`, `compaction`, `error`, and `raw`.

`provider` is an inference backend. Provider/model notation is exposed as a
provider id plus model id, for example `openai` and `gpt-6-sol`, or provider
catalog entries that intentionally use Codex provider IDs.

`mode` is Roder's policy mode. App-server clients see it in `thread/state` and
can change it with `thread/set_mode` or `settings/set_default_mode`.

## Method Index

Core:

| Method | Purpose |
| --- | --- |
| `initialize` | Startup handshake with active provider, model, and cwd. |
| `extensions/list` | List extension manifests and capability status. |
| `providers/list` | List providers, auth status, capabilities, and models. |
| `providers/configure` | Persist an API key for an inference provider or Jev browser tool. |
| `providers/select` | Select active default provider/model/reasoning; Manual-only legacy path. |
| `model/list` | List protocol model descriptors. |
| `model/select` | Select Manual provider/model or Auto routing mode. |
| `inference/routing/metrics` | Read adaptive inference routing decisions, estimated savings, and regret counters for a turn. |
| `inference/routing/status` | Read the latest adaptive inference routing decision status for a thread or turn. |
| `settings/get` | Read hosted web search mode, search-index status, shell command shell, default policy mode, model context-window override, and file-backed context status. |
| `settings/set_web_search` | Set hosted web search mode, or choose an external provider and save its API key. |
| `settings/set_image_model` | Choose the image provider and model used when a request names none. |
| `settings/set_search_index` | Enable or disable the persistent regex search index. |
| `settings/set_shell` | Set the shell used by the `shell` tool and default `exec_command` calls. |
| `settings/set_default_mode` | Set default policy mode. |
| `settings/set_model_context_window` | Set or reset the GPT and Claude context-window override. |
| `settings/set_file_backed_dynamic_context` | Enable or disable file-backed dynamic context. |
| `auth/codex/login` | Start Codex OAuth login. |
| `auth/codex/status` | Read Codex OAuth status. |
| `auth/codex/logout` | Clear Codex OAuth credentials. |
| `auth/supergrok/login` | Start Grok Build (xAI account) login. |
| `auth/supergrok/status` | Read Grok Build sign-in status. |
| `auth/supergrok/logout` | Clear Roder's Grok Build sign-in. `signed_in` stays true while the Grok Build CLI's own xAI sign-in is available. |
| `mcp/servers/list` | List configured MCP servers with their state, tools and sign-in, plus config files that could not be read. |
| `mcp/servers/add` | Add or replace a server: `{name, config, project?}`. `config` is the entry under `mcpServers`; `project` writes the workspace's `.mcp.json`. |
| `mcp/servers/remove` | Remove a server and its stored sign-in. |
| `mcp/servers/setEnabled` | Turn a server on or off: `{name, enabled}`. Turning on a project server approves its current entry. |
| `mcp/servers/reconnect` | Drop a server's connection and make a new one. |
| `mcp/servers/reload` | Read the MCP config files again. File changes are also noticed within about a second. |
| `mcp/servers/login` | Start a browser sign-in and return its `authUrl`. The state is `signingIn` until the browser returns to the app-server's machine. |
| `mcp/servers/logout` | Forget a server's sign-in. |
| `speech/providers/list` | List speech transcription providers and models. |
| `speech/transcribe` | Transcribe audio through a registered speech provider. |
| `speech/synthesis/providers/list` | List speech synthesis providers and TTS models. |
| `speech/synthesize` | Generate speech audio through a registered synthesis provider. |
| `stats/summary` | Local usage analytics window summary (turns, tools, tokens). Filters: `{filter: {sinceMs?, untilMs?, threadId?, toolName?, provider?, model?, limit?}}`. |
| `stats/tools` | Per-tool call/error counts and exact p50/p95/p99 durations; `sort`: `calls`/`p95`/`errors`/`underused`. |
| `stats/tokens` | Token totals grouped by `day`/`session`/`provider`/`model`/`workspace`. |
| `stats/sessions` | Per-thread turn/tool/error/token summaries with configured workspace labels. |
| `stats/backfill` | Idempotently replay JSONL thread events into the analytics store (`rebuild`, `bestEffort`). |
| `stats/export` | Write schema-versioned normalized JSONL to a server-side path (no inline payload). Responses never include prompt/output bodies; result limits are capped at 1000 rows. See `docs/roder-usage-analytics.md`. |

Threads and turns:

| Method | Purpose |
| --- | --- |
| `thread/start` | Create a thread. |
| `thread/list` | List threads. |
| `thread/read` | Read a thread with optional turns. |
| `thread/history/read` | Read a bounded chronological item page without loading a complete snapshot. |
| `thread/resume` | Resume a stored thread and return its first bounded history page and lifecycle snapshot. |
| `thread/unload` | Cancel and drain work, then release live resources while preserving the conversation. |
| `thread/rename` | Change the saved title of an idle thread. |
| `thread/branch` | Copy a conversation in the same workspace. |
| `thread/side/start` | Open a temporary, read-only side chat about a conversation. |
| `thread/side/end` | Stop and delete a side chat. |
| `thread/move` | Reassign a saved thread to another registered project. |
| `thread/delete` | Permanently remove a saved conversation from the JSONL store. |
| `thread/archive` | Archive a thread and remove it from active listings. |
| `thread/goal/get` | Read the thread goal state. |
| `thread/goal/set` | Create or update the thread goal state. |
| `thread/goal/clear` | Clear the thread goal state. |
| `turn/start` | Start a turn from rich text input. |
| `turn/steer` | Add user input to an active turn. |
| `turn/interrupt` | Interrupt an active turn. |
| `runtime/drain` | Stop admitting turns and boundedly interrupt/drain locally owned runtime work. |
| `lifecycle/metrics` | Read redacted process-local lifecycle counters. |
| `thread/state` | Read policy mode and pending approval and user-input requests. |
| `thread/set_mode` | Set the live policy mode. |
| `thread/set_agent_swarm_mode` | Enable or disable agent-swarm mode (global or per-thread). |
| `thread/set_service_tier` | Persist or clear the default inference service tier for one thread. |
| `thread/set_ultra_mode` | Enable or disable ultra mode (proactive multi-agent for any model). |
| `thread/resolve_approval` | Resolve a pending tool approval request. |
| `thread/resolve_user_input` | Resolve a pending model-requested user input request. |

Tools, commands, files, agents, and tasks:

| Method | Purpose |
| --- | --- |
| `tools/list` | List runtime tool specs. |
| `discovery/refresh` | Rebuild the lazy discovery catalog. |
| `discovery/groups` | List lazy discovery catalog groups. |
| `discovery/search` | Search lazy discovery items. |
| `discovery/read` | Read and optionally promote one discovery item. |
| `discovery/promote` | Promote one discovery item for a thread. |
| `discovery/promoted/list` | List promoted discovery items. |
| `discovery/promoted/clear` | Clear promoted discovery state. |
| `skills/list` | List skill descriptors and diagnostics visible to the runtime. |
| `skills/read` | Read one skill body by exact selector. |
| `skills/setEnabled` | Persist a skill enable/disable rule. |
| `skills/setExposure` | Persist a skill exposure rule. |
| `tools/call` | Directly call allowed workflow tools. |
| `commands/list` | List configured slash commands. |
| `commands/expand` | Expand a command to a model prompt and context blocks. |
| `commands/run` | Expand a command and start a turn. |
| `workspace/files/status` | Read workspace file-index state for registered roots. |
| `workspace/files/rebuild` | Build or refresh the app-server-owned workspace file index. |
| `workspace/files/children` | List workspace root or directory children for lazy file trees. |
| `workspace/files/query` | Ranked fuzzy query over indexed workspace files and directories. |
| `workspace/files/read` | Read a bounded text preview or binary metadata for an indexed workspace file. |
| `fs/readFile` | Low-level absolute host file read as base64. |
| `fs/readDirectory` | Low-level direct child listing for an absolute host directory. |
| `command/exec` | Run a non-PTY command subject to policy checks. |
| `agents/list` | List subagent definitions visible to the runtime. |
| `tasks/submit` | Submit a background task. |
| `tasks/list` | List task handles. |
| `tasks/get` | Read task handle plus logs. |
| `tasks/cancel` | Cancel a task. |
| `tasks/subscribe` | Return supported task event kinds. |
| `workflows/plan` | Draft and validate a dynamic workflow run without starting child agents. |
| `workflows/approve` | Approve or deny a planned workflow run. |
| `workflows/list` | List dynamic workflow run summaries. |
| `workflows/get` | Read one workflow run, optionally including script body and agents. |
| `workflows/pause` | Pause a workflow and optionally cancel running child agents. |
| `workflows/resume` | Resume a paused workflow. |
| `workflows/stop` | Stop a workflow run. |
| `workflows/restartAgent` | Restart one child agent in a workflow run. |
| `workflows/save` | Save a workflow run script as a reusable command. |
| `workflows/scripts/list` | List saved and built-in workflow command scripts. |
| `workflows/scripts/read` | Read one workflow command script. |
| `workflows/scripts/delete` | Delete a saved workflow command script. |
| `webwright/prepare` | Create a Webwright workspace with starter artifacts. |
| `webwright/submit` | Submit a Webwright browser task. |
| `webwright/artifacts` | Read a structured Webwright workspace summary. |
| `webwright/latestRun` | Read the latest Webwright run summary. |
| `webwright/verify` | Verify the latest Webwright run artifacts. |
| `webwright/report` | Read Task2UI-style report data. |
| `webwright/rerun` | Rerun a workspace `final_script.py` as a process task. |
| `webwright/setup` | Create a managed Python Playwright runtime and install a selected browser. |
| `webwright/export` | Export a sanitized Webwright workspace package. |
| `webwright/visualJudge` | Optionally judge the latest screenshot with the active image-capable provider. |
| `processes/list` | List Roder-owned local and remote processes. |
| `processes/get` | Read one process descriptor plus output tail. |
| `processes/stop` | Stop one Roder-owned process. |
| `processes/stopAll` | Stop every stoppable Roder-owned process. |
| `processes/subscribe` | Return supported process event kinds. |
| `automations/status` | Read scheduler ownership, store path, and run counters. |
| `automations/list` | List automation definitions. |
| `automations/create` | Register a scheduled Roder run. |
| `automations/update` | Patch an automation definition. |
| `automations/delete` | Disable an automation while preserving run history. Thread automations are removed. |
| `automations/runNow` | Queue an immediate automation run. |
| `automations/runs` | Read automation run history. |
| `automations/cancelRun` | Cancel a queued or running automation run. |
| `eval/reports/list` | List bounded eval report summaries from the workspace. |
| `eval/report/read` | Read one bounded eval report markdown body. |

Teams and panes:

| Method | Purpose |
| --- | --- |
| `team/start` | Start an agent team. |
| `team/list` | List active/persisted teams. |
| `team/read` | Read a team and mailbox messages. |
| `team/member/start` | Add a teammate. |
| `team/member/message` | Send a direct teammate message. |
| `team/member/interrupt` | Interrupt a teammate. |
| `team/member/focus` | Validate and acknowledge focused teammate. |
| `team/cleanup` | Cleanup team state. |
| `team/pane/focus` | Unsupported in headless app-server clients. |
| `team/pane/cleanup` | Unsupported in headless app-server clients. |

Roadmaps:

| Method | Purpose |
| --- | --- |
| `roadmap/list` | List roadmap Markdown documents in the workspace. |
| `roadmap/read` | Parse one roadmap document. |
| `roadmap/create` | Create a numbered `roadmap/{NN}-{slug}.md` plan. |
| `roadmap/patch` | Replace one exact text span in a roadmap document. |
| `roadmap/task/update` | Update one task checkbox; marking done requires evidence. |
| `roadmap/validate` | Validate one roadmap or all workspace roadmaps. |
| `roadmap/thread/list` | List threads attached to the active roadmap state. |
| `roadmap/thread/spawn` | Create and attach a generated roadmap thread id. |
| `roadmap/thread/attach` | Attach an existing thread id to a roadmap task. |
| `thread/roadmap/open` | Open a roadmap and enter roadmapping mode. |
| `thread/attach` | Alias for attaching an existing thread id to a roadmap task. |

Review, hunks, workflow imports, media, and memory:

| Method | Purpose |
| --- | --- |
| `turn/subagentTraces/list` | List subagent traces for a turn. |
| `turn/subagentTrace/read` | Read paged subagent trace deltas. |
| `plan/review/read` | Read a plan review. |
| `plan/review/comment` | Add a review comment and steer the turn. |
| `plan/review/rewrite` | Request a plan rewrite and steer the turn. |
| `plan/review/approve` | Approve a plan review. |
| `plan/review/reject` | Reject a plan review. |
| `review/start` | Run a read-only code review sub-turn and emit structured findings. |
| `review/publish` | Submit a completed review's findings through a review publisher. |
| `review/publishers/list` | List installed review publishers and their capabilities. |
| `vcs/status` | Read active version-control provider status and capabilities. |
| `vcs/changes/list` | List live provider changes against the resolved base. |
| `vcs/changes/read` | Read paged changed content for one provider-relative file. |
| `vcs/snapshot/create` | Create a provider history snapshot for selected paths. |
| `vcs/restore` | Restore selected paths where the provider supports it. |
| `vcs/lines/list` | List provider lines of work such as git branches. |
| `vcs/lines/switch` | Switch provider line of work when safe. |
| `vcs/sync` | Run provider sync operations such as fetch, pull, or push. |
| `workspace/list` | List registered workspaces and roots. |
| `workspace/create` | Create or replace a workspace from one or more roots. |
| `workspace/update` | Rename a workspace, replace roots, or change its default root. |
| `workspace/forget` | Remove a workspace registry entry. |
| `hunk/list` | List recorded hunks, optionally by turn/review. |
| `hunk/read` | Read a paged hunk diff. |
| `hunk/rollback` | Confirm and apply a hunk reverse patch. |
| `workspace/changes/list` | List observed VCS-reconciled shell/exec changes. |
| `workflow/scan` | Scan workflow imports. |
| `workflow/preview` | Preview workflow import items. |
| `workflow/enable` | Enable a workflow import. |
| `workflow/ignore` | Ignore a workflow import. |
| `workflow/refresh` | Re-scan and detect stale enabled imports. |
| `workflow/remove` | Remove an enabled workflow import decision. |
| `marketplaces/list` | List plugin marketplace descriptors. |
| `marketplaces/install_default` | Install one or all baked-in marketplace descriptors. |
| `marketplaces/add` | Add a local plugin marketplace descriptor. |
| `marketplaces/remove` | Remove a custom marketplace or disable a baked-in default. |
| `marketplaces/refresh` | Read and normalize a marketplace catalog. |
| `marketplaces/search` | Search de-duplicated marketplace plugins. |
| `marketplaces/plugin` | Read one marketplace plugin variant. |
| `plugins/preview_install` | Preview plugin install metadata and risk hints. |
| `plugins/install` | Record an installed marketplace plugin variant. |
| `plugins/install_all_variants` | Install every variant in a de-duplicated plugin group. |
| `plugins/list_installed` | List installed marketplace plugin variants. |
| `plugins/disable` | Mark an installed marketplace plugin variant disabled. |
| `plugins/uninstall` | Remove an installed marketplace plugin variant record. |
| `media/list` | List media artifacts. |
| `media/read` | Read artifact bytes as base64. |
| `media/thumbnail` | Read an artifact preview. |
| `media/delete` | Delete an artifact. |
| `media/attachToTurn` | Convert an artifact to a turn attachment/image. |
| `media/image/providers/list` | List image generation providers and models. |
| `media/image/generate` | Generate images into the media artifact store. |
| `artifact/list` | List thread-scoped file-backed context artifacts. |
| `artifact/read` | Read a paged artifact line range. |
| `artifact/grep` | Search an artifact with a literal query. |
| `artifact/tail` | Read the final lines of an artifact. |
| `artifact/delete` | Delete a Roder-owned context artifact. |
| `search_index/status` | Read persistent regex index state for a workspace. |
| `search_index/warmup` | Build the regex index if it is missing. |
| `search_index/rebuild` | Force rebuild the regex index. |
| `search_index/clear` | Remove the regex index store. |
| `index/status` | Read semantic code-index state and generation metadata. |
| `index/rebuild` | Rebuild the semantic code index. |
| `index/search` | Query proof-verified semantic code chunks. |
| `index/readChunk` | Read source for a specific code-index chunk. |
| `index/proofs/list` | List content proofs for indexed chunks. |
| `retrieval/recommendations` | Read retrieval router recommendations for a turn. |
| `retrieval/metrics` | Read retrieval outcome metrics for a turn. |
| `retrieval/promoted` | Read discovery/promotion state for a turn. |
| `memory/list` | List memory records. |
| `memory/read` | Read one memory. |
| `memory/save` | Save a memory. |
| `memory/update` | Update a memory. |
| `memory/delete` | Delete a memory. |
| `memory/query` | Search memories. |
| `memory/provider/list` | List embedding providers and selected provider. |
| `memory/provider/set` | Persist the embedding provider/model. |
| `memory/recall/preview` | Preview recall citations/results for a turn. |
| `knowledge/list` | List knowledge documents (filter by kind/tag/status). |
| `knowledge/read` | Read one knowledge document head or a prior revision. |
| `knowledge/save` | Save a new knowledge document. |
| `knowledge/update` | Revise a knowledge document (writes a new revision). |
| `knowledge/delete` | Archive a knowledge document (soft delete). |
| `knowledge/search` | Search knowledge documents with scored snippets. |
| `knowledge/links/set` | Add or remove a typed link between documents. |
| `knowledge/revisions/list` | List revisions for a knowledge document. |

## Detailed Method Reference

### `workflows/plan`

Purpose: Draft a dynamic workflow script, validate it, and return an
approval-gated run without launching child agents.

Request:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "prompt": "use a workflow to audit auth flows",
  "workspace": "/Users/example/project",
  "arguments": { "scope": "auth" }
}
```

Response:

```json
{
  "run": {
    "runId": "workflow-123",
    "status": "awaitingApproval",
    "script": {
      "name": "planned-workflow",
      "source": { "kind": "generated" },
      "hostApiVersion": 1
    },
    "phases": [{ "phaseId": "run", "name": "run", "status": "queued" }]
  },
  "approvalRequired": true
}
```

Behavior:

- Emits `workflows/drafted` and `workflows/approvalRequested`.
- `script` may be provided by clients that already have a workflow script;
  otherwise the app-server generates a constrained script from `prompt`.
- The script is validated before approval. The workflow runtime may coordinate
  child agents only through host APIs; scripts cannot directly run shell,
  access files, read secrets, use network, or call MCP.
- `arguments` are stored with the draft and passed to the runner only after
  approval.

Errors:

- Invalid JavaScript, unsupported host API versions, or denied ambient APIs
  return JSON-RPC error code `-32000` with details.

### `workflows/approve`

Purpose: Resolve the approval gate for a planned workflow run.

Request:

```json
{
  "runId": "workflow-123",
  "decision": "runOnce",
  "reason": "approved from desktop"
}
```

Response:

```json
{
  "approval": {
    "runId": "workflow-123",
    "decision": "runOnce",
    "approvedCapabilities": ["childAgents"]
  },
  "run": { "runId": "workflow-123", "status": "running" }
}
```

Behavior:

- `decision` is one of `runOnce`, `alwaysForScriptAndWorkspace`, or `deny`.
- Approving emits `workflows/approved`, `workflows/queued`, then runner
  lifecycle notifications such as `workflows/started`,
  `workflows/phaseStarted`, `workflows/agentStarted`, and terminal
  completion/failure events.
- Denying emits `workflows/denied` and returns a terminal failed run without
  launching child agents.

Errors:

- Unknown run ids or runs that are no longer awaiting approval return
  JSON-RPC error code `-32000`.

### `workflows/list` and `workflows/get`

Purpose: Render live or historical workflow progress.

Request:

```json
{ "threadId": "thread-123", "includeTerminal": true }
```

Response:

```json
{
  "runs": [
    {
      "runId": "workflow-123",
      "status": "completed",
      "title": "planned-workflow",
      "phaseCount": 2,
      "completedPhaseCount": 2,
      "agentCount": 12,
      "completedAgentCount": 11,
      "failedAgentCount": 1,
      "concurrencyPeak": 4,
      "elapsedMs": 12000
    }
  ]
}
```

`workflows/get` uses:

```json
{
  "runId": "workflow-123",
  "includeScriptBody": true,
  "includeAgents": true
}
```

Behavior:

- Summaries include phase counts, agent counts, failure counts, concurrency
  peak, elapsed time, report preview, and token usage when child agents report
  usage.
- `includeScriptBody` controls whether the returned `WorkflowScript` includes
  the script source body. `includeAgents` controls whether child agent rows are
  included.

### Workflow control methods

Purpose: Control an active or retained workflow run.

Requests:

```json
{ "runId": "workflow-123", "cancelRunningAgents": false, "reason": "user pause" }
```

```json
{ "runId": "workflow-123" }
```

```json
{ "runId": "workflow-123", "reason": "user stop" }
```

```json
{ "runId": "workflow-123", "agentId": "agent-1" }
```

Methods:

- `workflows/pause` pauses new child-agent launches and can request running
  child cancellation with `cancelRunningAgents`.
- `workflows/resume` resumes a paused run and reuses retained child results.
- `workflows/stop` emits a terminal stopped run.
- `workflows/restartAgent` invalidates and reruns one child agent when the run
  is still active.

Errors:

- Unknown run ids and invalid status transitions return JSON-RPC error code
  `-32000`.

### Workflow script methods

Purpose: Save, list, read, and delete reusable workflow command scripts.

Requests:

```json
{
  "runId": "workflow-123",
  "name": "audit-workflow",
  "scope": "workspace",
  "overwrite": false
}
```

```json
{ "workspace": "/Users/example/project", "includeUser": true, "includeBuiltin": true }
```

```json
{ "name": "deep-research", "source": "builtIn", "includeBody": true }
```

Behavior:

- `workflows/save` writes `.workflow.js` scripts either to the workspace
  workflow directory or the user workflow directory. Existing scripts are not
  replaced unless `overwrite` is true.
- `workflows/scripts/list` returns built-in scripts, user scripts, and
  workspace scripts according to the include flags.
- `workflows/scripts/delete` can remove a saved script record and, when
  requested, the backing file. Built-in scripts are read-only.

Notes:

- Dynamic workflow methods use the plural `workflows/*` namespace. Singular
  `workflow/*` methods remain reserved for workflow-import scanning and enable
  decisions.

### `initialize`

Purpose: Perform the app-server startup handshake.

Request:

```json
{}
```

Response:

```json
{
  "provider": "openai",
  "model": "gpt-6-sol",
  "cwd": "/Users/pz/w/roder"
}
```

Behavior:

- Reads the runtime default provider/model.
- Uses the process current directory for `cwd` when available.

Errors:

- None expected from the current handler beyond serialization/runtime failure.

### `providers/list`

Purpose: Discover provider auth state, models, and capabilities.

Request:

```json
{}
```

Response:

```json
{
  "active_backend": "roder",
  "active_provider": "openai",
  "active_model": "gpt-6-sol",
  "active_reasoning": "high",
  "selectionMode": {
    "type": "manual",
    "provider": "openai",
    "model": "gpt-6-sol",
    "reasoning": "high"
  },
  "routingOptions": [
    {
      "id": "local:coding",
      "label": "Auto: Coding",
      "routerId": "local",
      "baseline": {
        "backend": "roder",
        "provider": "openai",
        "model": "gpt-6-sol"
      },
      "profile": "coding",
      "objective": "cost",
      "available": true,
      "metadata": {}
    }
  ],
  "providers": [
    {
      "id": "openai",
      "name": "OpenAI",
      "description": "OpenAI Responses API",
      "auth_type": "api_key",
      "auth_label": "OPENAI_API_KEY",
      "authenticated": true,
      "auth_detail": null,
      "recommended": true,
      "sort_order": 0,
      "capabilities": {
        "streaming": true,
        "tool_calls": true,
        "tool_search": true,
        "image_input": true
      },
      "models": []
    }
  ]
}
```

Behavior:

- Providers are sorted by `sortOrder`, then name.
- `routingOptions` is a sibling list of selectable Auto modes contributed by
  registered inference routers. These are not inserted into provider `models`
  and are only present when routing is enabled, the configured router is
  registered, and the option resolves to a real baseline provider/model.
- `selectionMode` describes the current picker selection. Manual mode carries
  a concrete provider/model/reasoning. Auto mode carries a router option id,
  router id, display label, optional profile, optional reasoning, and a real
  concrete baseline.
- OAuth providers report `authenticated` by checking the relevant token store.
- `capabilities.tool_search` means the provider can map Roder's canonical
  provider-native tool-search hint into its native request body. It does not
  bypass Roder tool permissions, hooks, policy modes, or transcript events.
- OpenRouter is exposed as provider `openrouter`; its built-in fallback model
  id is `x-ai/grok-build-0.1`, so clients should keep provider and model fields
  separate instead of splitting model ids on every slash.
- Fireworks is exposed as provider `fireworks`; its model ids are account-scoped
  strings such as `accounts/fireworks/models/qwen3-235b-a22b`, so clients must
  preserve the full model string after the provider id.
- Model listing failures for an individual provider are treated as an empty
  model list.

### `providers/configure`

Purpose: Persist an API key for a registered API-key inference provider or the
Jev browser tool provider.

Request:

```json
{
  "provider": "openrouter",
  "api_key": "sk-..."
}
```

Response:

```json
{
  "provider": "openrouter",
  "authenticated": true
}
```

Behavior:

- Requires the provider to be registered in the runtime inference registry,
  except `jev`, which configures the `jev_browse` tool provider. Jev is not
  selectable as an inference model. Its key may also come from `JEV_API_KEY`.
- OpenRouter API keys are configured with provider `openrouter`; optional
  attribution headers are read from config or environment, not from this method.
- Fireworks API keys are configured with provider `fireworks`; environment and
  config resolution use Fireworks-specific variables such as `FIREWORKS_API_KEY`
  and never fall back to OpenAI credentials.
- Writes the key to the user config only when the app-server was created with
  user-config persistence enabled.

Errors:

- Empty or unknown providers return code `-32602`.
- Empty API keys return code `-32602`.
- Disabled user-config persistence returns code `-32000`.

### `providers/select`

Purpose: Select the active provider, model, and optional reasoning effort.
This is the legacy Manual-only selection method; new clients should use
`model/select`.

Request:

```json
{
  "backend": "roder",
  "provider": "openai",
  "model": "gpt-6-sol",
  "reasoning": "high"
}
```

Response:

```json
{
  "backend": "roder",
  "provider": "openai",
  "model": "gpt-6-sol",
  "reasoning": "high"
}
```

Behavior:

- Calls the runtime provider selector.
- Persists defaults only when the app-server was created with user-config
  persistence enabled.

Errors:

- Runtime provider/model validation errors return code `-32000` with
  `data.details`.

### `model/select`

Purpose: Select either a concrete Manual model or a configured Auto routing
option.

Manual request:

```json
{
  "selection": {
    "type": "manual",
    "backend": "roder",
    "provider": "openai",
    "model": "gpt-6-sol",
    "reasoning": "high"
  },
  "threadId": "thread-123"
}
```

Auto request:

```json
{
  "selection": {
    "type": "auto",
    "optionId": "local:coding"
  },
  "threadId": "thread-123"
}
```

Response:

```json
{
  "selectionMode": {
    "type": "auto",
    "optionId": "local:coding",
    "routerId": "local",
    "label": "Auto: Coding",
    "baseline": {
      "provider": "openai",
      "model": "gpt-6-sol"
    },
    "profile": "coding",
    "reasoning": "high"
  },
  "provider": "openai",
  "model": "gpt-6-sol",
  "reasoning": "high",
  "modelProfile": "gpt-6-sol"
}
```

Behavior:

- Manual selection validates a real provider/model/reasoning and bypasses
  routing on normal turns.
- Auto selection validates a configured routing option from `routingOptions`.
  Normal turns use the option baseline as the default provider/model and invoke
  the selected router before inference.
- Passing `threadId` updates that thread's selection mode. Omitting `threadId`
  updates process-local default picker state; Manual defaults can also be
  persisted when user-config persistence is enabled.

Errors:

- Unknown Manual providers/models return code `-32000` with `data.details`.
- Unknown or unavailable Auto option ids return code `-32602`.

### `speech/synthesis/providers/list`

Purpose: Discover registered text-to-speech providers, auth state, synthesis
capabilities, and TTS models.

Request:

```json
{}
```

Response:

```json
{
  "providers": [
    {
      "id": "xiaomi-mimo",
      "name": "Xiaomi MiMo Speech Synthesis",
      "authType": "api_key",
      "authLabel": "MIMO_API_KEY",
      "authenticated": false,
      "capabilities": {
        "batch": true,
        "streaming": false,
        "builtinVoices": true,
        "voiceDesign": true,
        "voiceClone": true,
        "prompt": true
      },
      "models": [
        {
          "id": "mimo-v2.5-tts",
          "name": "MiMo V2.5 TTS"
        }
      ]
    }
  ]
}
```

Behavior:

- Providers are sorted by `sortOrder`, then name.
- Model listing failures for an individual provider are treated as an empty
  model list.
- Xiaomi MiMo TTS providers share provider ids with the corresponding billing
  provider: `xiaomi-mimo` and `xiaomi-mimo-token-plan`.

### `speech/synthesize`

Purpose: Generate audio from text through a registered speech synthesis
provider.

Request:

```json
{
  "provider": "xiaomi-mimo",
  "model": "mimo-v2.5-tts",
  "text": "Hello from Roder.",
  "voice": "Chloe",
  "audioFormat": "wav",
  "prompt": "Warm, clear narration."
}
```

Response:

```json
{
  "provider": "xiaomi-mimo",
  "model": "mimo-v2.5-tts",
  "audio": {
    "bytesBase64": "...",
    "mimeType": "audio/wav",
    "filename": null
  },
  "durationMillis": null,
  "providerResponseId": "chat-response-id",
  "metadata": {}
}
```

Behavior:

- If `provider` is omitted, the first registered speech synthesis provider is
  used.
- If `model` is omitted, the provider's first listed synthesis model is used.
- `voiceSample` accepts the same `bytesBase64`, `mimeType`, and `filename`
  shape as speech transcription audio payloads.

### `settings/get`

Purpose: Read runtime settings that app-server clients commonly expose.

Request:

```json
{}
```

Response:

```json
{
  "web_search": { "mode": "cached" },
  "search_index": { "enabled": true },
  "shell": { "shell": "bash", "options": ["zsh", "bash"] },
  "default_backend": "roder",
  "default_provider": "openai",
  "default_model": "gpt-6-sol",
  "default_reasoning": "medium",
  "default_mode": "default",
  "agent_swarm_mode": false,
  "ultra_mode": false,
  "file_backed_dynamic_context": true,
  "model_context_window": 500000
}
```

Notes:

- `web_search.mode` is one of `disabled`, `cached`, or `live`.
- `search_index.enabled` controls the persistent regex search-index methods.
- `shell.shell` is the active shell used by the `shell` tool and by
  `exec_command` calls that do not pass a `shell` override. `shell.options`
  lists selectable shells for UI clients.
- `default_backend`, `default_provider`, `default_model`, `default_reasoning`,
  and `default_mode` initialize client controls; per-turn overrides are supplied
  to `turn/start`.
- `default_mode` is a `PolicyMode` value from `roder-api`.
- `agent_swarm_mode` is the runtime-global agent-swarm mode default; use
  `thread/set_agent_swarm_mode` with an optional `threadId` for per-thread
  overrides (see [`docs/agent-swarm-mode.md`](../agent-swarm-mode.md)).
- `ultra_mode` is the runtime-global ultra mode default (proactive multi-agent
  for any model); use `thread/set_ultra_mode` with an optional `threadId` for
  per-thread overrides (see [`docs/ultra-mode.md`](../ultra-mode.md)).
- `file_backed_dynamic_context` controls whether long tool output, command
  output, and compaction source material are written to context artifacts.
- `model_context_window` is an optional positive integer token override for
  catalogued GPT models on OpenAI and Codex and Claude models on Anthropic and
  Claude Code. It is the configured
  value, not the effective per-model window; the latter is capped at the selected
  model's supported maximum. When unset, the field is `null` and the model's
  catalog default applies.

### `settings/set_web_search`

Purpose: Change hosted web-search mode, or choose an external provider.

Request:

```json
{
  "mode": "live"
}
```

Response:

```json
{
  "web_search": { "mode": "live" }
}
```

Behavior:

- Updates runtime state immediately.
- Persists `disabled`, `cached`, or `live` to config when persistence is enabled.
- `external_provider` (`firecrawl`, `tavily`, `perplexity`, `parallel` or
  `synthetic`) selects that provider instead of changing the hosted mode. It
  requires persistence and applies immediately: the next model request in every
  thread uses it, and hosted search is turned off. Setting `mode` without a
  provider removes the external search tools. Providers this build leaves out are
  not listed in `providers`, and choosing one is rejected with `-32602`. So is a
  provider with no usable key, or any provider while `RODER_WEB_SEARCH_MODE` sets
  another mode.
- `external_api_key` saves a key for `external_provider`, replacing any saved key.
  Omit it to keep the current key. A blank key, or a key without a provider, is
  rejected with `-32602`.
- `external_api_key_from_env: true` removes the saved key so the provider reads its
  environment variable. It is rejected with `-32602` when the variable is not set.
- Responses never include a key. Each entry in `providers` reports `configured`,
  `api_key_saved` (saved in config, which wins), `api_key_env` (the variable's name)
  and `api_key_env_set` (whether the app-server process has it).

### `settings/set_image_model`

Purpose: Choose the image model used when a request names none. Applies to
running threads. Fails when the model is unknown or its provider has no API key.
`media/image/providers/list` reports the choices and the current one.

Request, and response:

```json
{
  "provider": "google",
  "model": "gemini-nano-banana-3"
}
```

### `settings/set_search_index`

Purpose: Enable or disable the persistent regex search index used by fast
workspace grep-style lookups.

Request:

```json
{
  "enabled": false
}
```

Response:

```json
{
  "search_index": { "enabled": false }
}
```

Behavior:

- Updates the process-wide search-index setting immediately.
- Persists the setting to user config when app-server config persistence is
  enabled.
- Publishes `search_index/statusChanged` after the setting changes so clients
  can refresh index status displays.

### `settings/set_shell`

Purpose: Change the shell used by command execution tools.

Request:

```json
{
  "shell": "zsh"
}
```

Response:

```json
{
  "shell": { "shell": "zsh", "options": ["zsh", "bash"] }
}
```

Behavior:

- Updates runtime state immediately for future `shell` tool calls and
  `exec_command` calls without an explicit `shell` parameter.
- `exec_command.shell` remains a per-call override.
- Persists `[tools].shell` when app-server config persistence is enabled.

Errors:

- Empty `shell` returns JSON-RPC code `-32602`.

### `settings/set_default_mode`

Purpose: Change the default policy mode.

Request:

```json
{
  "mode": "default"
}
```

Response:

```json
{
  "default_mode": "default"
}
```

Behavior:

- Calls runtime policy-mode update with reason `settings default mode`.
- Persists a config value only when user-config persistence is enabled.

### `settings/set_model_context_window`

Purpose: Set the working context window for GPT models on OpenAI and Codex and
Claude models on Anthropic and Claude Code, or reset to each model's catalog default.

Request:

```json
{
  "model_context_window": 500000
}
```

Response:

```json
{
  "model_context_window": 500000,
  "config_path": "/home/user/.roder/config.toml"
}
```

Behavior:

- Accepts a positive integer token count. Send
  `{ "model_context_window": null }` or `{}` to clear the override.
  A successful reset returns `model_context_window: null`.
- Applies process-wide on the next native inference request. Delegated Codex
  and Claude Code backend sessions apply the budget before the next new turn, not when steering
  an already active delegated turn. It is not a per-thread or per-turn override.
- Persists the root `model_context_window` config key when user-config
  persistence is enabled. Clearing the override removes that key.
  Persistence completes before runtime state changes, so a failed write leaves
  the live setting unchanged.
- `config_path` identifies the user config file even when persistence is
  disabled; it does not confirm that a write occurred.
- Emits no setting-change notification. Refresh `settings/get` and model
  metadata after a successful change.
- Caps the effective window at the selected model's supported maximum.
  Native GPT-6 and GPT-5.6 models default to 500,000 tokens and support up to
  872,000; smaller-window models such as GPT-5.5 remain capped at their supported
  maxima (272,000 for GPT-5.5). Claude models default to 500,000 and support up
  to 1,000,000, or their own maximum if smaller. Other providers are unaffected.
- Automatic compaction follows the effective window at the existing 90%
  watermark (approximately 450,000 tokens for a 500,000-token window).
  Explicit global or model-profile compaction limits take precedence, but
  cannot exceed the effective context window.

Errors:

- Zero returns JSON-RPC code `-32602` with
  `model_context_window must be positive`.
- A config-write failure returns JSON-RPC code `-32000` without applying the
  new runtime value.

See [context-window configuration](../roder-context-and-entrypoints.md#gpt-and-claude-context-windows)
for the config-file and TUI controls.

### `settings/set_file_backed_dynamic_context`

Purpose: Enable or disable file-backed dynamic context.

Request:

```json
{
  "enabled": false
}
```

Response:

```json
{
  "enabled": false
}
```

Behavior:

- Updates runtime state immediately.
- When disabled, Roder falls back to bounded inline truncation and local
  compaction summaries without writing new context artifacts.
- Existing artifacts remain readable through `artifact/*` methods.
- Persists `[context].file_backed_dynamic_context` when user-config persistence
  is enabled.

### `auth/codex/*`, `auth/supergrok/*`

Purpose: Manage provider OAuth credentials for Codex and Grok Build.

For `auth/supergrok/*`, an xAI sign-in kept by the Grok Build CLI counts when
Roder has none of its own. `status` then reports `signed_in: true` with that
account's email, if known. `logout` clears only Roder's sign-in and returns the
resulting status, so `signed_in` can still be `true`.

Request:

```json
{}
```

Response:

```json
{
  "signed_in": true,
  "account_id": "acct_123"
}
```

Behavior:

- `login` runs the provider login flow and returns `signedIn: true`.
- `status` returns whether tokens are present.
- `logout` clears tokens and returns `signedIn: false`.

Errors:

- Token-store or login-flow errors return code `-32000` with `data.details`.

### Workspace registry methods

Purpose: Register project containers and their admitted filesystem roots.

Examples:

```json
{
  "method": "workspace/create",
  "params": {
    "name": "roder",
    "roots": [
      { "path": "/Users/pz/w/roder", "name": "backend" },
      { "path": "/Users/pz/w/roder-desktop", "name": "desktop" }
    ],
    "defaultRootPath": "/Users/pz/w/roder"
  }
}
```

```json
{
  "method": "workspace/update",
  "params": {
    "workspaceId": "ws_abc123",
    "name": "roder platform",
    "defaultRootId": "root_desktop"
  }
}
```

Behavior:

- `workspace/list` returns persisted workspaces. When the runtime has a
  workspace path, the registry seeds an initial single-root workspace for it.
- `workspace/create` accepts one or more root inputs and returns the resulting
  `Workspace`. Root paths must be absolute existing directories. Duplicate
  canonical paths collapse to one root.
- `workspace/update` can rename the workspace, replace the root set, and set
  `defaultRootId`. Replacing roots regenerates root ids from canonical paths and
  preserves id stability for roots that remain in the workspace.
- `workspace/forget` removes the registry entry. It does not delete files or
  thread history.

Errors:

- Relative paths, missing directories, empty root sets, unknown workspace ids,
  and unknown default/root ids return JSON-RPC error code `-32602`.

### `thread/start`

Purpose: Create a thread.

Request:

```json
{
  "workspaceId": "ws_abc123",
  "rootId": "root_abc123",
  "model": "gpt-6-sol",
  "modelProvider": "openai",
  "reasoning": "high",
  "toolAllowlist": ["edit", "read_file"],
  "developerInstructions": "You are embedded in HostApp.",
  "externalTools": [
    {
      "name": "acme_lookup",
      "description": "Look up Acme workspace state.",
      "parameters": { "type": "object", "properties": { "query": { "type": "string" } } }
    }
  ],
  "ephemeral": false
}
```

Response:

```json
{
  "thread": {
    "id": "thread-123",
    "preview": "Untitled thread",
    "modelProvider": "openai",
    "model": "gpt-6-sol",
    "createdAt": 1770000000,
    "updatedAt": 1770000000,
    "status": {
      "type": "idle",
      "activeTurnId": null,
      "activeFlags": []
    },
    "workspaceId": "ws_abc123",
    "rootId": "root_abc123",
    "cwd": "/Users/pz/w/roder",
    "toolAllowlist": ["edit", "read_file"],
    "developerInstructions": "You are embedded in HostApp.",
    "externalTools": [
      {
        "name": "acme_lookup",
        "description": "Look up Acme workspace state.",
        "parameters": { "type": "object", "properties": { "query": { "type": "string" } } }
      }
    ]
  },
  "model": "gpt-6-sol",
  "modelProvider": "openai",
  "reasoning": "high",
  "workspaceId": "ws_abc123",
  "rootId": "root_abc123",
  "cwd": "/Users/pz/w/roder"
}
```

Behavior:

- Optional `serviceTier` (for example `"ultrafast"`) sets the thread's persistent
  inference service tier. It is returned as `thread.serviceTier` by start, read,
  and list operations and survives a server restart. Omission uses the provider
  default. Conversation forks inherit the setting.


- Creates a persisted runtime thread in a registered workspace/root with
  optional provider/model.
- `workspaceId` is required. `rootId` is optional and defaults to the
  workspace's `defaultRootId`.
- `cwd` is optional. When omitted, it defaults to the selected root path. When
  supplied, it must be the selected root or a child path of that root.
- Stores the selected provider/model/reasoning for later `turn/start` overrides.
- If `reasoning` is omitted, returns and stores the effective reasoning effort for the selected model.
- `toolAllowlist` is optional. When present, it must be non-empty; an explicit
  empty array is rejected with invalid params. Every turn on the thread
  advertises only the listed tools, intersected with the runtime-level
  allowlist, and tool calls outside that intersection are refused at dispatch
  with an error tool result. Other threads are unaffected.
- `developerInstructions` is optional. When present, the text is added to the
  developer slot of every turn's inference request, layered under the harness
  system prompt and ahead of harness addenda.
- `externalTools` is optional. Each entry is a JSON-schema tool spec executed
  by the client, not the server. The tools are advertised to the model on every
  turn of the thread as given (allowlists do not filter them); an external tool
  shadows a built-in tool with the same name. When the model calls one, the
  server emits `thread/toolExecutionRequested` and waits for `tools/resolve`.
- All three values persist in thread metadata and are surfaced on the `thread`
  object returned by `thread/start` and `thread/read`.
- Emits `thread/started`.
- `ephemeral` is accepted by the DTO but is not currently used by the handler.

### `thread/list`

Purpose: Bootstrap or refresh a thread list.

When started with `roder app-server --backend codex`, Roder serves this method
from Codex's stored thread list for the current directory and merges sessions
opened in this app-server process. `thread/read` resumes a Codex thread id and
maps its saved turns into Roder items.

Request:

```json
{
  "limit": 100
}
```

Response:

```json
{
  "data": [
    {
      "id": "thread-123",
      "preview": "Fix tests",
      "modelProvider": "openai",
      "createdAt": 1770000000,
      "updatedAt": 1770000100,
      "status": { "type": "idle", "activeTurnId": null, "activeFlags": [] },
      "workspaceId": "ws_abc123",
      "rootId": "root_abc123",
      "cwd": "/Users/pz/w/roder",
      "name": "Fix tests"
    }
  ],
  "nextCursor": null,
  "backwardsCursor": null
}
```

Behavior:

- Lists persisted runtime threads sorted by newest `updatedAt` first.
- Applies `limit` when supplied.
- Merges in protocol threads that are in memory but not yet persisted.
- Threads include `workspaceId`, `rootId`, and `cwd` when persisted metadata has
  workspace registry data.
- Cursor fields are currently always null.

### `thread/history/read`

Read recent transcript items or an older page without hydrating a full thread.
Use `thread/resume` to open an interactive session, then call this method
with its cursor to load older history. A history read does not run resume
hooks or reconcile lifecycle state. `thread/read` with `includeTurns: true`
returns a complete snapshot.

```json
{
  "threadId": "thread-123",
  "limit": 160,
  "maxBytes": 2097152
}
```

The result is `{ "thread": { "...": "thread metadata", "turns": [] },
"before": "opaque-cursor-or-null", "hasMore": true }`. Items and turns are
chronological; a page can contain only part of a large turn. For older items,
send the returned cursor as `before`. The default limits are 160 items initially
and 120 on older pages, with a maximum of 200 and a 2 MiB serialized-item budget.
A single oversized item is returned alone to guarantee progress.

Cursors are exclusive, scoped to a thread, and opaque to clients. Merge pages by
stable turn/item IDs, keeping newer live updates on overlap. Turn timestamps,
status, error, usage, and finish reason are retained. An unknown thread returns
`{ "thread": null, "before": null, "hasMore": false }`. Invalid or stale cursors
produce an error instead of restarting from an arbitrary offset.

The default JSONL store maintains a disposable SQLite projection/seek index.
Normal reads select only the requested items; no complete thread snapshot is
loaded or retained for paging. A missing index for an older thread is rebuilt
by streaming committed log records once, without constructing a full snapshot.
Subsequent reads and appends process only the indexed records or new log suffix.
Stores and provider-specific backends without this capability report an
explicit unsupported error; there is no full-read paging fallback.

### Claude Code backend

Launch `roder app-server --backend claude-code` on the machine where an
authenticated `claude` CLI is installed. Use `--yolo` to select Claude
Code bypass permissions, or the default policy for ordinary approvals.

Build a conversation UI with the same calls and notifications as the Roder
TUI:

1. Call `initialize` to confirm `provider: "claude-code"`.
2. Call `model/list` for the installed CLI's available model aliases and
   `reasoningEfforts`. Call `thread/start` with `workspaceId`, an absolute
   `cwd`, and optional `model` and `reasoning`. The response contains the
   Roder thread ID.
3. Call `turn/start` with text items such as
   `{"threadId":"<id>","input":[{"type":"text","text":"Explain this project."}]}`.
4. Render `turn/started`, `item/started`, `item/agentMessage/delta`,
   `item/completed`, and `turn/completed`. Tool items contain the native
   name, arguments, output, and result state. Assistant text is delivered
   incrementally when Claude supplies display batches. `turn/progress`
   carries optional updates such as
   `{"threadId":"<id>","turnId":"<turn>","workingStatus":"Combobulating…"}`.
   Terminal turns and saved history include `turn.usage` when Claude reports
   tokens for the main conversation. The totals sum the observed API requests
   for that turn. Prompt tokens include cache reads and writes, with separate
   `cached_prompt_tokens` and `cache_creation_prompt_tokens` fields.
   `context_tokens` describes the most recent request.
5. Handle `thread/approvalRequested` with `thread/resolve_approval`.
   The first prompt waits for a workspace trust decision if Claude requires
   one. Tool approvals use the same notification and response. Handle
   supported single-choice questions using `thread/userInputRequested` and
   `thread/resolve_user_input`; key the answers by the question IDs.
6. Use `turn/interrupt` to stop, `thread/unload` to release the live PTY,
   and `thread/resume` plus `thread/history/read` to reopen structured
   history. History pages contain whole turns and use the first included
   turn ID as the cursor for the previous page.

Use one structured turn at a time. Choose Roder policy when opening the
thread. Call `model/select` with `threadId` and a manual selection to change
the model or effort while idle. The harness reopens the private PTY and
resumes Claude's native context; `auto` leaves effort to Claude's defaults.
A model or effort change during a turn is rejected.

Call `turn/steer` with `threadId`, `expectedTurnId`, and a text `prompt` to
submit a correction to Claude's native queue. The result contains the same
`turnId`. This acknowledges submission, not the time Claude reads the
correction. A stale turn ID, an approval or question, or an unavailable or
nonempty native composer returns JSON-RPC error `-32000`. Attachments are
not supported for steering.

Roder persists submitted input and the final structured turn. Claude
maintains its own native session context.

#### Terminal diagnostics

`backendCapabilities.terminal` in `initialize` indicates these optional
diagnostic methods. A conversation UI needs no terminal polling.

| Method | Params | Result |
| --- | --- | --- |
| `thread/terminal/read` | `{"threadId":"<id>"}` | Plain-text screen with `columns`, `rows`, `lines`, zero-based `cursor`, `readyForTurn`, `closed`, and `exitCode`. |
| `thread/terminal/input` | `{"threadId":"<id>","input":{"kind":"key","key":"Enter"}}` | `{"ok":true}` |
| `thread/terminal/resize` | `{"threadId":"<id>","columns":100,"rows":30}` | `{"ok":true}` |

Input supports single-line `{"kind":"text","text":"…"}`, bracketed
`{"kind":"paste","text":"…"}`, and keys such as `Enter`, `Escape`,
`Up`, `Down`, `BSpace`, `Tab`, and `C-c`. Text and paste each accept
up to 256 KiB. The viewport is limited to 20–400 columns by 8–200 rows.
Use `{"kind":"command","command":"workflows"}` to open Claude's Dynamic
workflows menu and `{"kind":"command","command":"tasks"}` for Claude's
Background view, which includes subagent activity. Wait for
`readyForTurn: true` before opening a menu. Then read the screen and forward
the menu's keys through the terminal methods.
A structured turn uses the app-server's text, tool, and user interaction
events. Invalid requests return JSON-RPC error `-32000`.

### `thread/resume`

Open a stored session and return the first bounded page of its transcript.
The request accepts `threadId`, `limit`, and `maxBytes` with the initial-page
defaults from `thread/history/read`. For example:

```json
{"threadId": "thread-123", "limit": 160}
```

The result contains `thread`, `before`, and `hasMore` with the same shapes as
`thread/history/read`, plus a `lifecycle` snapshot. The runtime reconciles
stale turns and emits `ThreadLoaded`, which runs the session-start hook once
for that thread in the runtime. Call `thread/history/read` with the returned
cursor for older items. Hosted credentials require both read and write scopes.

An unknown thread returns an empty page and an empty lifecycle snapshot.
Stores and provider backends without bounded history return an unsupported
error.

### `thread/read`

Purpose: Read one thread, optional turns/items, and its durable turn-lifecycle
snapshot.

Request:

```json
{
  "threadId": "thread-123",
  "includeTurns": true
}
```

Response:

```json
{
  "thread": {
    "id": "thread-123",
    "preview": "Fix tests",
    "modelProvider": "openai",
    "createdAt": 1770000000,
    "updatedAt": 1770000100,
    "status": { "type": "idle", "activeTurnId": null, "activeFlags": [] },
    "workspaceId": "ws_abc123",
    "rootId": "root_abc123",
    "cwd": "/Users/pz/w/roder",
    "usage": {
      "prompt_tokens": 100,
      "completion_tokens": 10,
      "total_tokens": 110,
      "cached_prompt_tokens": 92,
      "cache_hit_rate": 0.92
    },
    "turns": [
      {
        "id": "turn-123",
        "items": [],
        "itemsView": "default",
        "status": "completed",
        "usage": {
          "prompt_tokens": 100,
          "completion_tokens": 10,
          "total_tokens": 110,
          "cached_prompt_tokens": 92,
          "cache_hit_rate": 0.92
        }
      }
    ]
  },
  "lifecycle": {
    "records": [
      {
        "threadId": "thread-123",
        "turnId": "turn-123",
        "state": "completed",
        "cleanup": "completed",
        "ownership": "provider_cleanup_confirmed",
        "timestamp": "2026-07-17T12:00:00Z"
      }
    ],
    "corruptRecordCount": 0
  }
}
```

Behavior:

- Reads a persisted thread snapshot first.
- Falls back to persisted thread metadata and then in-memory protocol threads.
- Includes aggregate thread `usage` and per-turn `usage` when provider usage
  was reported; `cache_hit_rate` is `cached_prompt_tokens / prompt_tokens`.
- Thread usage counts that thread's own work, not its descendants. Cumulative
  metadata includes `accounted_turn_ids`, the durable set of terminal turns
  already included in the counters; clients must not sum inherited fork history.
- Completed, failed, and interrupted turns retain observed usage. Active-turn
  native compaction contributes to the terminal turn total as well as thread
  metadata. Provider usage that was never reported remains unavailable.
- `lifecycle.records` contains the latest valid durable lifecycle record for
  each turn. A record has `threadId`, `turnId`, `state`, `cleanup`, `ownership`,
  optional `reason`, and RFC 3339 `timestamp`.
- `state` is one of `running`, `interrupt_requested`, `interrupted`,
  `completed`, `failed`, or `recovery_needed`. `cleanup` is one of
  `not_requested`, `requested`, `completed`, `timed_out`, or `unknown`.
- `ownership` is `runtime_task_only`, `provider_cleanup_pending`, or
  `provider_cleanup_confirmed`. It describes the strongest redacted cleanup
  acknowledgement the runtime has observed; only
  `provider_cleanup_confirmed` means a provider reported its owned cleanup path
  complete. It is not a host-PID or remote-job inspection API.
- Reading a persisted thread reconciles a durable `running` or
  `interrupt_requested` record that has no locally active turn to
  `recovery_needed` with reason `runtime_restart`. Clients must not render
  those records as completed work.
- `corruptRecordCount` is a redacted diagnostic count of malformed or invalid
  lifecycle extension records skipped while loading. Valid records remain
  readable; raw malformed payloads are not returned.
- Returns `{"thread": null}` when the thread is unknown.

### `thread/unload`

Purpose: Cancel and drain a thread's active work and release its live resources
without archiving or deleting the conversation.

Request:

```json
{"threadId": "thread-123"}
```

Response:

```json
{}
```

Behavior:

- Serializes with native turn admission for this thread. Other threads keep running.
- Pauses an active goal, interrupts all active turns, and waits for terminal cleanup.
- Closes the cached remote runner, evicts its live session and item caches, removes
  app-server thread/model caches, and clears the thread's MCP token.
- Leaves persisted metadata, transcript, model/provider settings, and runner
  binding available for later native turns or ACP recovery.
- Applies a 30-second deadline. Unknown threads return `-32002`; failed or timed-out
  cleanup returns a server error. Backend-close failure retains the cached runner
  so a subsequent unload can retry.

### `thread/rename`

Set the saved title for an idle native conversation. The name is trimmed and
must be nonempty and single-line. Refresh `thread/list` after success to pick
up the title and preview on other clients.

Request

```json
{ "threadId": "thread-123", "name": "Review changes" }
```

Response

```json
{ "threadId": "thread-123", "name": "Review changes" }
```

Invalid names return `-32602`. All native saved-thread actions in this section
require a single non-reserved conversation ID. Running turns, unfinished
cleanup and storage errors return `-32000` with `data.details`. Wait for the
turn to finish before retrying.

### `thread/branch`

Copy an idle native conversation into a new thread in the same working
directory. Omit `fromTurnId` to include the entire conversation or pass a
saved turn ID to branch immediately before that turn.

Request

```json
{ "threadId": "thread-123" }
```

Response with selected `thread` fields

```json
{
  "thread": {
    "id": "thread-456",
    "name": "Review changes (fork)",
    "parentThreadId": "thread-123",
    "cwd": "/Users/me/project",
    "status": { "type": "idle", "activeTurnId": null, "activeFlags": [] }
  }
}
```

The server emits `thread/started` with the new thread. Use `thread/resume`
with its ID to load copied user messages and final answers. The child
inherits model settings and the parent's effective permission mode. Tool
execution, approvals, automation and ownership of any worktree stay with the
parent. Native branches omit the optional draft prompt and images. Unknown
branch points and runner-bound threads return `-32000`. Use `thread/fork`
when the new conversation needs its own checkout.

### `thread/side/start`

Open a temporary side chat that knows the conversation so far. Unlike
`thread/branch`, the source thread may be running.

Request

```json
{ "threadId": "thread-123" }
```

Response with selected `thread` fields

```json
{
  "thread": {
    "id": "thread-789",
    "name": "Review changes (side chat)",
    "parentThreadId": "thread-123",
    "toolAllowlist": ["read_file", "list_files", "grep", "glob", "web_search"]
  }
}
```

Send questions with `turn/start` and the returned ID, and stream the answers
like any other turn. The side thread:

- starts with copied user messages and final answers, but no tool output;
- inherits the parent's model and effective permission mode;
- may use only the listed read-only tools that the parent also allows, and does
  not wait for the parent's running tools;
- is left out of `thread/list` and emits no `thread/started`.

Unknown threads and runner-bound threads return `-32000`. Backends other than
Roder reject the method.

### `thread/side/end`

Stop any running answer and delete a side chat. Call this when the user closes
it. A side chat left open when the app-server exits stays in saved history.

Request

```json
{ "threadId": "thread-789" }
```

Response

```json
{ "threadId": "thread-789" }
```

Only IDs returned by `thread/side/start` in the same app-server process are
accepted, so this cannot delete a normal conversation. Other IDs return
`-32000`.

### `thread/move`

Reassign an idle local thread to a registered project. Resolve the destination
with `workspace/list` or `workspace/create` on the same server first. The
optional `rootId` defaults to the workspace's default root.

Request

```json
{ "threadId": "thread-456", "workspaceId": "ws-2", "rootId": "root-2" }
```

Response

```json
{ "threadId": "thread-456", "cwd": "/Users/me/other-project" }
```

The history and ID stay intact. The next turn uses the selected directory.
No workspace files are moved. Refresh the saved thread before sending more
input. A stale turn request racing a move can fail with `-32000`. Unknown
roots or unsupported request fields such as a raw `cwd` return `-32602`.
The hosted gateway disallows this method. Worktree-bound and runner-bound
threads, active goals and event subscriptions prevent a move and return
`-32000`. Pause goals and cancel subscriptions before retrying.

### `thread/delete`

Permanently remove an idle native conversation from the JSONL store.
Obtain user confirmation before calling this method. The server removes
saved thread data and releases live caches. Workspace files and any owned
worktree remain on disk.

Request

```json
{ "threadId": "thread-456" }
```

Response

```json
{ "threadId": "thread-456", "deleted": true }
```

The JSONL store reserves the removed ID to reject late writes. Missing or
already archived IDs return `deleted: false`. Active goals and stores without
delete support return `-32000`. After a successful deletion, refresh
`thread/list` and discard local state for that ID.

### `thread/archive`

Purpose: Archive a thread and remove it from active app-server thread
lists.

Request:

```json
{
  "threadId": "thread-123"
}
```

Response:

```json
{
  "threadId": "thread-123",
  "archived": true
}
```

Behavior:

- Requires an idle thread. Pause active goals and wait for turn cleanup before archiving.
- Moves saved JSONL data into the archive and clears cached protocol state,
  selected model and thread credentials after a successful archive.
- Missing or already archived IDs return `archived: false` with the JSONL store.
- After archive, `thread/list` no longer returns the thread and `thread/read`
  returns `{ "thread": null }`.

Errors:

- Thread-store or archive failures return code `-32000` with `data.details`.

### `thread/goal/get`

Purpose: Read the durable goal state for a thread.

Request:

```json
{
  "threadId": "thread-123"
}
```

Response:

```json
{
  "goal": {
    "threadId": "thread-123",
    "objective": "Ship the goal parity slice",
    "status": "active",
    "tokenBudget": 20000,
    "tokensUsed": 1200,
    "timeUsedSeconds": 180,
    "createdAt": "2026-05-22T09:00:00Z",
    "updatedAt": "2026-05-22T09:03:00Z"
  }
}
```

Behavior:

- Returns `{ "goal": null }` when no goal is set.
- Goal status is one of `active`, `paused`, `blocked`, `usageLimited`,
  `budgetLimited`, or `complete`.

### `thread/goal/set`

Purpose: Create or update the durable goal state for a thread.

Request:

```json
{
  "threadId": "thread-123",
  "objective": "Ship the goal parity slice",
  "status": "active",
  "tokenBudget": 20000
}
```

Response:

```json
{
  "goal": {
    "threadId": "thread-123",
    "objective": "Ship the goal parity slice",
    "status": "active",
    "tokenBudget": 20000,
    "tokensUsed": 0,
    "timeUsedSeconds": 0,
    "createdAt": "2026-05-22T09:00:00Z",
    "updatedAt": "2026-05-22T09:00:00Z"
  }
}
```

Behavior:

- Creates a goal when `objective` is supplied and no goal exists.
- Updates only supplied fields when a goal already exists.
- `objective` must be non-empty and at most 4000 characters.
- `tokenBudget`, when supplied, must be positive. Send `null` to clear the
  budget.
- Emits `thread/goal/updated` after a goal is created or updated.

### `thread/goal/clear`

Purpose: Clear the durable goal state for a thread.

Request:

```json
{
  "threadId": "thread-123"
}
```

Response:

```json
{
  "cleared": true
}
```

Behavior:

- Returns `false` when no goal existed.
- Emits `thread/goal/cleared` when a goal was removed.

### `turn/start`

Purpose: Start a turn on a thread.

Request:

```json
{
  "threadId": "thread-123",
  "input": [
    { "type": "text", "text": "inspect this repo" }
  ],
  "modelProvider": "openai",
  "model": "gpt-6-sol",
  "reasoning": "high",
  "policyMode": "default"
}
```

Response:

```json
{
  "turnId": "turn-123"
}
```

Behavior:

- Optional `serviceTier` overrides the tier for this turn only. Precedence is
  turn `serviceTier`, then persisted thread `serviceTier`, then provider config.
  Omission or null inherits the thread setting; use `"default"` to explicitly
  request standard processing for one turn. Provider/model support determines
  whether a requested tier is available; the provider's reported tier is retained
  in token usage. A request queued as same-turn steering retains the active
  turn's captured service tier.


- Concatenates text input blocks with newlines.
- Uses `prompt` as a transition fallback only when text input is empty.
- If the thread already has an active runtime turn, queues the input as
  same-turn steering and returns that active `turnId`.
- Otherwise uses explicit model/provider/reasoning overrides first, then the
  thread selection, then runtime defaults. If `policyMode` is supplied, applies
  it to the selected thread before starting the turn. This does not change
  the server default or other threads.
- Starts a runtime turn with the thread's persisted workspace and records the
  active turn id for optional `turn/interrupt`.

Notifications:

- `turn/started`
- `thread/status/changed` with status `running`
- zero or more typed item-event notifications such as `item/started`,
  `item/agentMessage/delta`, `item/reasoning/textDelta`, and `item/completed`
- optional wait-state notifications: `thread/approvalRequested`,
  `thread/userInputRequested`, or
  `thread/toolExecutionRequested`, paired with their corresponding resolved
  notifications when the client answers
- zero or more `turn/lifecycleUpdated` notifications as runtime lifecycle
  state changes
- terminal `turn/completed`
- `thread/status/changed` with status `idle`

### `turn/steer`

Purpose: Send additional user input to an active turn.

Request:

```json
{
  "threadId": "thread-123",
  "expectedTurnId": "turn-123",
  "input": [
    { "type": "text", "text": "also check the app-server tests" }
  ]
}
```

Response:

```json
{
  "turnId": "turn-123"
}
```

Behavior:

- Requires `expectedTurnId`.
- Converts rich text input using the same logic as `turn/start`.
- Calls runtime steering for the supplied turn id.

### `turn/interrupt`

Purpose: Interrupt a turn.

Request:

```json
{
  "threadId": "thread-123"
}
```

Response:

```json
{
  "turnId": "turn-123"
}
```

Behavior:

- Uses `turnId` when supplied.
- Otherwise looks up the active turn recorded by `turn/start`.
- Removes the active-turn record after interrupting.
- Requests interruption; it does not itself provide a bounded whole-runtime
  drain result. Observe `turn/lifecycleUpdated` and terminal turn events for
  the persisted cleanup outcome.

Errors:

- If no `turnId` is supplied and no active turn is known, returns code
  `-32602` with message `no active turn for thread ...`.

### `runtime/drain`

Purpose: Prepare a local app-server runtime for shutdown by rejecting new turns,
interrupting active turns, and waiting for turn cleanup plus app-server-owned
background task/process cleanup.

Request:

```json
{
  "timeoutMs": 5000
}
```

`timeoutMs` is optional. When it is omitted, the app-server uses its effective
`[lifecycle].shutdown_drain_timeout_ms` policy, which defaults to 5000 ms.
Explicit values are clamped to the inclusive range 1 through 45000 ms.

Response:

```json
{
  "status": "clean",
  "interruptedTurnIds": ["turn-123"],
  "quiescedTaskIds": ["task-123"],
  "cancelledTaskIds": [],
  "stoppedProcessIds": ["process-123"]
}
```

Behavior:

- Stops accepting new turns in this runtime before it snapshots work to drain.
- Requests shutdown interruption for all locally owned active turns and waits
  for their runtime cleanup paths.
- Drains app-server-owned background tasks and processes in parallel under the
  same timeout budget.
- Emits normal turn notifications, including `turn/lifecycleUpdated` and any
  terminal `turn/completed` events produced before the deadline.
- Repeated calls are safe; they continue draining the currently active or
  already-draining local work.

Result fields:

- `status` is `clean`, `deadline_exceeded`, or `persistence_failed`.
  `deadline_exceeded` also covers background task/process cleanup that did not
  finish within the budget. `persistence_failed` means a lifecycle persistence
  write failed during the drain.
- `interruptedTurnIds` identifies turns selected for interruption.
- `remainingTurnIds` and `remainingProcessIds`, when present, identify work
  still owned by the runtime at the deadline.
- `quiescedTaskIds`, `cancelledTaskIds`, and `stoppedProcessIds`, when present,
  identify observed background cleanup actions. Empty arrays are omitted.

This is a local runtime lifecycle operation, not a remote host or arbitrary OS
process shutdown API.

### `lifecycle/metrics`

Purpose: Read fixed, redacted lifecycle counters for the current app-server
process. This is an observability surface, not a thread or process inspection
method.

Request:

```json
{}
```

Response:

```json
{
  "metrics": {
    "shutdownDrainCount": 3,
    "cleanShutdownCount": 2,
    "deadlineExceededCount": 1,
    "persistenceFailedCount": 0,
    "restartReconciliationCount": 1,
    "lifecyclePersistenceFailureCount": 0,
    "shutdownDrainDurationMsTotal": 517,
    "providerCleanupConfirmedCount": 1,
    "providerCleanupTimedOutCount": 0,
    "providerCleanupUnknownCount": 2
  }
}
```

Behavior:

- All counters are process-local and start at zero when the app-server starts.
- The drain outcome and duration counters cover the combined runtime and
  app-server-owned background task/process drain result. Restart and provider
  cleanup counters are reported by the runtime.
- The field names are fixed. The response never contains provider names, command
  lines, PIDs, process IDs, thread IDs, turn IDs, prompts, or credentials.
- `providerCleanupConfirmedCount` records an explicit provider cleanup
  acknowledgement. `providerCleanupTimedOutCount` and
  `providerCleanupUnknownCount` make limitations visible; clients must inspect
  each turn's durable lifecycle `ownership` value before claiming an external
  child or remote job was reaped.

### `thread/state`

Purpose: Read the runtime default policy mode. Supply `threadId` to read an
existing thread's effective mode and pending prompts instead. Unknown thread
IDs return `-32602`.

A client attaching to an existing thread should subscribe to live events, then
request `thread/state` with `{"threadId":"thread-123"}`. The optional arrays
`pendingUserInputs` and `pendingApprovals` contain the original user-input and
approval event payloads still awaiting an answer, oldest first. Match live
events by `request_id` or `approval_id`. Submit the recovered ID through
`thread/resolve_user_input` or `thread/resolve_approval`. Closing a client
connection leaves these requests with the running app-server.

Request:

```json
{}
```

Response:

```json
{
  "mode": "default"
}
```

### `thread/set_mode`

Supported modes are `default`, `accept_all`, and `bypass`. Roder Flash always
uses `bypass`, regardless of the CLI default.

Purpose: Set the live runtime default, or persist one thread's mode when
`threadId` is supplied. Roder-managed threads keep their override across unload and process restart.
An attached external backend keeps a per-thread override for the lifetime of
its loaded session, including while desktop windows are closed. Team policy restrictions still take precedence.
Stored policy errors fail closed; scoped reads return an error rather than
reporting a successful mode selection.

Request:

```json
{
  "threadId": "thread-123",
  "mode": "accept_all",
  "reason": "client toggle"
}
```

Response:

```json
{
  "mode": "accept_all"
}
```

### `thread/set_service_tier`

Purpose: Set the persistent default tier for one existing thread.

Request:

```json
{"threadId": "thread-123", "serviceTier": "ultrafast"}
```

Response:

```json
{"threadId": "thread-123", "serviceTier": "ultrafast"}
```

Behavior:

- Applies to subsequent turns on this thread; other threads and provider config
  are unchanged. An active turn keeps its captured tier.
- Send `"serviceTier": null` to clear the thread default and inherit the provider
  config. The response includes `"serviceTier": null`; thread read/list omit the
  cleared optional field.
- Per-turn `turn/start.serviceTier` takes precedence without changing this setting.
- Thread metadata persists the setting across server restarts. No new lifecycle
  notifications are emitted; use `thread/read` to retrieve the current value.

Errors:

- Blank strings return invalid params; unknown threads return not found.
- Storage errors return an internal error. Provider-specific tier/model support
  is evaluated by the inference provider when the next turn runs.

### `thread/set_ultra_mode`

Purpose: Enable or disable ultra mode (proactive multi-agent policy for any
model). See [`docs/ultra-mode.md`](../ultra-mode.md).

Request:

```json
{
  "enabled": true,
  "trigger": "manual",
  "threadId": "thread-123"
}
```

Response:

```json
{
  "enabled": true,
  "threadId": "thread-123"
}
```

Notes:

- `trigger` is `manual` (persistent toggle) or `task` (one-shot). Defaults to
  `manual`.
- When `threadId` is set, the toggle is a per-thread override and does not
  change the runtime-global default exposed by `settings/get`.
- When `threadId` is omitted, the runtime-global default is toggled.
- Emits `UltraModeChanged` / notification `ultra/modeChanged`.

### `thread/resolve_approval`

Purpose: Resolve a pending tool approval.

Request:

```json
{
  "approvalId": "approval-123",
  "approved": true
}
```

Response:

```json
{
  "resolved": true
}
```

### `thread/resolve_user_input`

Purpose: Resolve a pending `request_user_input` tool request.

Request:

```json
{
  "requestId": "input-123",
  "answers": {
    "choice": "continue"
  }
}
```

Response:

```json
{
  "resolved": true
}
```

### `workspace/files/status`

Purpose: Read app-server-owned workspace file index state. This is the
canonical status method for file trees, quick-open, and mention pickers.

Request:

```json
{
  "workspaceId": "ws_abc123",
  "rootId": "root_abc123"
}
```

`rootId` is optional. When omitted, status aggregates all registered roots in
the workspace.

Response:

```json
{
  "status": {
    "workspaceId": "ws_abc123",
    "state": "ready",
    "stale": false,
    "fileCount": 12874,
    "directoryCount": 932,
    "roots": [
      {
        "rootId": "root_abc123",
        "rootName": "roder",
        "state": "ready",
        "stale": false,
        "fileCount": 12874,
        "directoryCount": 932,
        "buildTimeMs": 47,
        "indexedAtMs": 1770000100
      }
    ]
  }
}
```

States are `missing`, `building`, `ready`, `stale`, and `failed`.

### `workspace/files/rebuild`

Purpose: Build or refresh the workspace file index in the app-server.

Request:

```json
{
  "workspaceId": "ws_abc123",
  "rootId": "root_abc123"
}
```

`rootId` is optional. When omitted, all roots are rebuilt.

Response:

```json
{
  "status": {
    "workspaceId": "ws_abc123",
    "state": "ready",
    "stale": false,
    "fileCount": 12874,
    "directoryCount": 932,
    "roots": []
  }
}
```

Behavior:

- Emits `workspace/files/statusChanged` with `building`, then emits a terminal
  `ready` or `failed` status.
- Caches indexes per canonical root path. Switching A to B and back to A
  reuses the root cache when the root path is unchanged.

`turn/lifecycleUpdated` is emitted whenever Roder records a lifecycle
transition in the runtime. It carries stable identifiers and classifications only; provider
command lines, process handles, and credentials are not exposed:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "lifecycle": {
    "threadId": "thread-123",
    "turnId": "turn-123",
    "state": "interrupt_requested",
    "cleanup": "requested",
    "ownership": "provider_cleanup_pending",
    "reason": "user_interrupt",
    "timestamp": "2026-07-17T12:00:00Z"
  }
}
```

Lifecycle `reason`, when present, is `user_interrupt`, `shutdown`,
`deadline_exceeded`, `provider_failure`, `runtime_restart`, or
`runtime_failure`. While `state` is `interrupt_requested`, the accompanying
`thread/status/changed` notification remains `running` and includes the
`interrupting` active flag. Terminal lifecycle states, including
`recovery_needed`, produce idle thread status.
- Selecting a different root or reordering roots does not invalidate identical
  root indexes.
- Git repositories use an ignore-respecting tracked plus untracked file
  enumerator. Non-git roots use an ignore-aware filesystem walk.
- The index is complete; response limits are applied only to query results.

### `workspace/files/children`

Purpose: Return direct children for lazy file trees.

Request workspace roots:

```json
{
  "workspaceId": "ws_abc123"
}
```

Request children inside one root:

```json
{
  "workspaceId": "ws_abc123",
  "rootId": "root_abc123",
  "path": "roadmap"
}
```

Response:

```json
{
  "status": {
    "workspaceId": "ws_abc123",
    "state": "ready",
    "stale": false,
    "roots": [],
    "fileCount": 12874,
    "directoryCount": 932
  },
  "entries": [
    {
      "rootId": "root_abc123",
      "rootName": "roder",
      "path": "roadmap/001-desktop-custom-user-extensions.md",
      "name": "001-desktop-custom-user-extensions.md",
      "kind": "file",
      "hasChildren": false,
      "size": 4096,
      "modifiedMs": 1770000100
    }
  ]
}
```

Behavior:

- Without `rootId`, returns one directory entry per registered root.
- With `rootId`, `path` is a relative directory path inside that root. Empty
  path or omitted `path` lists the root's direct children.
- Paths must be relative and cannot escape the root.
- Results are direct children only. Clients expand directories by issuing
  another `workspace/files/children` request.

### `workspace/files/query`

Purpose: Ranked fuzzy file and directory query for tree search, `@mentions`,
and command-p quick-open.

Request:

```json
{
  "workspaceId": "ws_abc123",
  "query": "desktop custom",
  "limit": 20
}
```

Response:

```json
{
  "status": {
    "workspaceId": "ws_abc123",
    "state": "ready",
    "stale": false,
    "roots": [],
    "fileCount": 12874,
    "directoryCount": 932
  },
  "matches": [
    {
      "entry": {
        "rootId": "root_abc123",
        "rootName": "roder",
        "path": "roadmap",
        "name": "roadmap",
        "kind": "directory",
        "hasChildren": true
      },
      "score": 1200,
      "matchPositions": [0, 1, 2, 3, 4, 5, 6]
    },
    {
      "entry": {
        "rootId": "root_abc123",
        "rootName": "roder",
        "path": "roadmap/001-desktop-custom-user-extensions.md",
        "name": "001-desktop-custom-user-extensions.md",
        "kind": "file",
        "hasChildren": false
      },
      "score": 824,
      "matchPositions": [12, 13, 14]
    }
  ],
  "indexedFileCount": 12874
}
```

Behavior:

- `rootId` is optional. Omit it to query all roots in the workspace.
- Exact basename and path-segment matches rank above weaker path and
  subsequence matches.
- `limit` clamps the response size. It does not cap the underlying index.

### `workspace/files/read`

Purpose: Read a bounded preview for a selected indexed workspace file.

Request:

```json
{
  "workspaceId": "ws_abc123",
  "rootId": "root_abc123",
  "path": "roadmap/001-desktop-custom-user-extensions.md",
  "offset": 0,
  "limit": 65536
}
```

Response:

```json
{
  "entry": {
    "rootId": "root_abc123",
    "rootName": "roder",
    "path": "roadmap/001-desktop-custom-user-extensions.md",
    "name": "001-desktop-custom-user-extensions.md",
    "kind": "file",
    "hasChildren": false
  },
  "encoding": "utf8",
  "text": "# Desktop Custom User Extensions\n",
  "offset": 0,
  "limit": 65536,
  "totalBytes": 4096,
  "hasMore": false,
  "truncated": false
}
```

Behavior:

- `path` is relative to the selected root and must already be indexed.
- Text reads snap offsets and ends to UTF-8 character boundaries.
- Binary files return `encoding: "binary"` and no `text`.
- Unsupported text encodings return `encoding: "unsupported"` and no `text`.
- Large files are bounded and report `hasMore` or `truncated` for preview UI.
- VCS badges in file trees should be overlaid by matching these relative paths
  against `vcs/changes/list`; VCS status is not embedded in file entries.

### `fs/readFile`

Purpose: Low-level absolute host file read.

Request:

```json
{
  "path": "/Users/pz/w/roder/README.md"
}
```

Response:

```json
{
  "dataBase64": "IyBSb2Rlcgo="
}
```

Errors:

- Relative paths return code `-32602` and message `path must be absolute`.
- Filesystem read errors return code `-32000` with `data.details`.

### `fs/readDirectory`

Purpose: Low-level direct child listing for an absolute host directory.

Request:

```json
{
  "path": "/Users/pz/w/roder/docs"
}
```

Response:

```json
{
  "entries": [
    { "fileName": "api.md", "isDirectory": false, "isFile": true }
  ]
}
```

Behavior:

- Entries are sorted by `fileName`.
- Only direct children are returned.
- Workspace file trees, mentions, and quick-open clients should use
  `workspace/files/*` instead of recursively calling this method.

### `command/exec`

Purpose: Run a one-off non-PTY command under the current policy mode.

Request:

```json
{
  "command": ["cargo", "test", "-p", "roder-app-server"],
  "processId": "process-123",
  "cwd": "/Users/pz/w/roder",
  "env": {
    "RUST_LOG": "info",
    "NO_COLOR": null
  },
  "timeoutMs": 30000,
  "outputBytesCap": 1048576,
  "streamStdoutStderr": true
}
```

Response when `streamStdoutStderr` is false:

```json
{
  "exitCode": 0,
  "stdout": "ok\n",
  "stderr": "",
  "stdoutArtifact": {
    "id": "artifact-123",
    "kind": "command_stdout",
    "threadId": "app-server",
    "turnId": "process-123",
    "byteCount": 2097152,
    "lineCount": 1200,
    "sourceToolId": "process-123",
    "label": "stdout",
    "createdAt": "2026-05-20T18:00:00Z"
  }
}
```

Response when `streamStdoutStderr` is true:

```json
{
  "exitCode": 0,
  "stdout": "",
  "stderr": "",
  "stdoutArtifact": {
    "id": "artifact-123",
    "kind": "command_stdout",
    "threadId": "app-server",
    "turnId": "process-123",
    "byteCount": 2097152,
    "lineCount": 1200,
    "sourceToolId": "process-123",
    "label": "stdout",
    "createdAt": "2026-05-20T18:00:00Z"
  }
}
```

Behavior:

- Requires `command` to be non-empty.
- `cwd` must be absolute when supplied.
- Default timeout is 30000 ms unless `disableTimeout` is true.
- Default output cap is 1048576 bytes unless `disableOutputCap` is true.
- When streaming is enabled, `processId` is required and stdout/stderr are sent
  as `command/exec/outputDelta` notifications.
- When stdout or stderr exceeds the output cap, the capped inline stream is
  preserved and the full stream is written as a context artifact. Responses
  include `stdoutArtifact` or `stderrArtifact` descriptors when those artifacts
  are created. Command artifacts are scoped to thread `app-server` and turn
  `processId`.
- Command execution is checked by the runtime policy gate as a `shell` tool.

Unsupported:

- `tty`, `streamStdin`, and resize via `size` return code `-32004` with
  `data.kind: "unsupported"`.

Validation:

- `disableTimeout` cannot be combined with `timeoutMs`.
- `disableOutputCap` cannot be combined with `outputBytesCap`.

### `tools/list`

Purpose: List tools available to the runtime.

Request:

```json
{}
```

Response:

```json
{
  "tools": [
    {
      "name": "exec_command",
      "description": "Run a command",
      "input_schema": {}
    }
  ]
}
```

### `tools/call`

Purpose: Directly call selected workflow tools.

Request:

```json
{
  "thread_id": "thread-123",
  "tool_name": "get_goal",
  "arguments": {}
}
```

Response:

```json
{
  "text": "",
  "data": {},
  "is_error": false
}
```

Behavior:

- Only `get_goal`, `create_goal`, and `update_goal` can be called directly.
- Other tool names return code `-32602`.

### `tools/resolve`

Purpose: Complete a pending host-executed external tool call published via
`thread/toolExecutionRequested`.

Request:

```json
{
  "requestId": "exttool-9b6d6c2e",
  "output": "2 open threads",
  "isError": false
}
```

Response:

```json
{
  "resolved": true
}
```

Behavior:

- External tools are declared per thread via the `externalTools` param on
  `thread/start`. When the model calls one, the server emits
  `thread/toolExecutionRequested` with `requestId`, `threadId`, `turnId`, and
  `call` (`{ "id", "name", "arguments" }`), then pauses that tool call.
- `tools/resolve` feeds `output` back to the model as the tool result
  (`isError` marks it as a failed call) and the turn continues. The server then
  emits `thread/toolExecutionResolved` with `outcome: "resolved"`.
- A call left unresolved past the server timeout (default 300s) fails with a
  timeout error tool result, emits `thread/toolExecutionResolved` with
  `outcome: "timedOut"`, and the turn continues.
- `turn/interrupt` cancels pending calls for that turn and emits
  `thread/toolExecutionResolved` with `outcome: "cancelled"`.
- `resolved` is `false` when `requestId` is unknown, already resolved, timed
  out, or cancelled.

### Discovery methods

Purpose: Inspect and promote lazily discovered tools, skills, workflows,
artifacts, and other capability descriptions without loading the full catalog
into every model prompt.

Examples:

```json
{
  "method": "discovery/search",
  "params": {
    "query": "grep",
    "groupId": "tools",
    "limit": 10
  }
}
```

```json
{
  "method": "discovery/read",
  "params": {
    "itemId": "tool:builtin-coding-tools/grep",
    "promote": true,
    "threadId": "thread-123",
    "turnId": "turn-123"
  }
}
```

Behavior:

- `discovery/refresh` rebuilds the catalog from the runtime's registered
  discovery providers.
- `discovery/groups` returns catalog group metadata for client filters.
- `discovery/search` returns bounded matching items and auth/redaction status
  when the provider exposes it.
- `discovery/read` returns the full item payload and can promote the item into
  a thread/turn when `promote` is true.
- `discovery/promote`, `discovery/promoted/list`, and
  `discovery/promoted/clear` manage promoted capability state for model
  context.

Notifications:

- Discovery runtime events are forwarded as `discovery/catalogBuilt`,
  `discovery/itemUpdated`, `discovery/authRequired`, `discovery/itemRead`,
  `discovery/itemPromoted`, `discovery/promotionReused`,
  `discovery/warmCacheHit`, and `discovery/promotionExpired` when the
  underlying runtime emits them.

### Skills methods

Purpose: List, read, and configure the skill catalog visible to the runtime.

List:

```json
{
  "method": "skills/list",
  "params": {}
}
```

```json
{
  "skills": [
    {
      "id": "builtin:vcs-snapshot",
      "name": "vcs-snapshot",
      "canonicalPath": "roder-builtin://vcs-snapshot/SKILL.md",
      "source": "builtIn",
      "exposure": "direct_only",
      "activation": "enabled",
      "description": "Create scoped VCS snapshots from the current workspace state.",
      "experimental": false
    }
  ],
  "diagnostics": []
}
```

Read:

```json
{
  "method": "skills/read",
  "params": {
    "selector": { "path": "roder-builtin://vcs-snapshot/SKILL.md" }
  }
}
```

Mutate:

```json
{
  "method": "skills/setEnabled",
  "params": {
    "selector": { "name": "vcs-snapshot" },
    "enabled": false
  }
}
```

```json
{
  "method": "skills/setExposure",
  "params": {
    "selector": { "path": "roder-builtin://vcs-snapshot/SKILL.md" },
    "exposure": "global"
  }
}
```

Behavior:

- `skills/list` returns `SkillDescriptor` values plus catalog diagnostics.
  Descriptors include `canonicalPath`, `source`, `exposure`, `activation`,
  `description`, optional `shortDescription`, `experimental`, diagnostics, and
  optional `agentMetadata`.
- `skills/read` returns `{ "skill": null }` when the selector does not match
  exactly one skill.
- `selector` is either `{ "name": "..." }` or `{ "path": "..." }`.
- `skills/setEnabled` and `skills/setExposure` persist canonical skill config
  rules when app-server config persistence is enabled and return the refreshed
  `skills` plus `diagnostics`.

Errors:

- Mutating an unknown skill returns code `-32602` with message
  `Invalid params: skill not found`.
- Mutating by ambiguous name returns code `-32602` and a message that lists the
  canonical paths to select by.

Notifications:

- Runtime skill events are forwarded as `skills/catalogLoaded`,
  `skills/configApplied`, `skills/activationResolved`,
  `skills/indexRendered`, `skills/invoked`, `skills/autoActivated`, and
  `skills/skipped` when emitted.

### `commands/list`

Purpose: List available slash commands.

With an active Pi-backed session, pass `{"threadId":"pi-session-id"}` to
include its extension commands, prompt templates, and skills. Their
`source` values are `pi:extension`, `pi:prompt`, and `pi:skill`. Roder
commands retain precedence on name collisions. Invoke a Pi command by
submitting `/name` and its arguments in `turn/start` when the thread is idle;
do not use `commands/expand`. While a turn is active, the response includes
Pi's last discovered catalog, if any, without interrupting its work.

Built-in commands include workflow commands such as `snapshot`, `roadmap`,
`webwright:run`, and `webwright:craft`. The Webwright commands bind the
built-in `webwright` skill during expansion, so clients should preserve returned
context blocks rather than trying to reimplement the browser-agent prompt.

Request:

```json
{}
```

Response:

```json
{
  "commands": [
    {
      "name": "test",
      "description": "Run tests",
      "argument_hint": "[package]",
      "source": "builtin",
      "model": null,
      "agent": null,
      "has_shell_includes": false,
      "has_url_includes": false
    }
  ]
}
```

### `commands/expand`

Purpose: Expand a command into prompt text and context blocks without running
it.

Request:

```json
{
  "name": "test",
  "arguments": "roder-app-server",
  "workspace": "/Users/pz/w/roder"
}
```

Response:

```json
{
  "command": {
    "name": "test",
    "description": "Run tests",
    "argument_hint": "[package]",
    "source": "builtin",
    "model": null,
    "agent": null,
    "has_shell_includes": false,
    "has_url_includes": false
  },
  "message": "Run tests for roder-app-server",
  "context_blocks": [],
  "allowed_tools": [],
  "model": null,
  "agent": null
}
```

Errors:

- Unknown commands return code `-32602`.
- Disabled command configuration returns code `-32000`.
- Missing workspace resolution returns code `-32000`.

### `commands/run`

Purpose: Expand a command and start a turn with the expanded prompt.

Request:

```json
{
  "thread_id": "thread-123",
  "name": "test",
  "arguments": "roder-app-server",
  "workspace": "/Users/pz/w/roder"
}
```

Response:

```json
{
  "turn_id": "turn-123",
  "expanded": {
    "command": {
      "name": "test",
      "description": "Run tests",
      "argument_hint": "[package]",
      "source": "builtin",
      "model": null,
      "agent": null,
      "has_shell_includes": false,
      "has_url_includes": false
    },
    "message": "Run tests for roder-app-server",
    "context_blocks": [],
    "allowed_tools": [],
    "model": null,
    "agent": null
  }
}
```

### `tasks/submit`

Purpose: Submit a background task to a registered executor.

Request:

```json
{
  "executor_id": "task",
  "input": { "prompt": "summarize docs" },
  "thread_id": "thread-123",
  "turn_id": "turn-123",
  "workspace": "/Users/pz/w/roder"
}
```

Response:

```json
{
  "task": {
    "task_id": "task-123",
    "executor_id": "task",
    "status": "running"
  }
}
```

Behavior:

- Uses explicit `workspace`, then runtime workspace, then process cwd.
- If a remote runner is selected, creates a runner session for the task.
- Errors if the selected remote runner provider is not installed.

### `tasks/list`, `tasks/get`, `tasks/cancel`, `tasks/subscribe`

Purpose: Inspect and manage background tasks.

Examples:

```json
{
  "method": "tasks/get",
  "params": { "task_id": "task-123" }
}
```

```json
{
  "task": {
    "task_id": "task-123",
    "executor_id": "task",
    "status": "completed"
  },
  "logs": [
    { "stream": "stdout", "chunk": "done\n", "timestamp": "2026-05-18T12:00:00Z" }
  ],
  "dropped_bytes": 0
}
```

Errors:

- Unknown task ids return code `-32602`.

`tasks/subscribe` currently returns:

```json
{
  "subscribed": true,
  "event_kinds": [
    "task.started",
    "task.output",
    "task.completed",
    "task.failed",
    "task.cancelled"
  ]
}
```

### `webwright/setup`, `webwright/prepare`, `webwright/submit`, `webwright/artifacts`, `webwright/latestRun`, `webwright/verify`, `webwright/report`, `webwright/rerun`, `webwright/export`, `webwright/visualJudge`

Purpose: Drive Roder's first-party Webwright browser task workflow through the
app-server without requiring TUI filesystem scraping.

Key request shapes:

```json
{
  "method": "webwright/setup",
  "params": {
    "browser": "firefox",
    "dryRun": false
  }
}
```

```json
{
  "method": "webwright/prepare",
  "params": {
    "task": "Open the fixture page and extract the heading",
    "mode": "run",
    "taskId": "fixture-heading",
    "workspace": "/Users/pz/w/roder"
  }
}
```

```json
{
  "method": "webwright/rerun",
  "params": {
    "workspace": ".roder/webwright/fixture-heading",
    "workspaceRoot": "/Users/pz/w/roder"
  }
}
```

```json
{
  "method": "webwright/export",
  "params": {
    "workspace": ".roder/webwright/fixture-heading",
    "workspaceRoot": "/Users/pz/w/roder",
    "outputDir": ".roder/webwright-exports/fixture-heading"
  }
}
```

```json
{
  "method": "webwright/visualJudge",
  "params": {
    "workspace": ".roder/webwright/fixture-heading",
    "workspaceRoot": "/Users/pz/w/roder",
    "enabled": true
  }
}
```

Setup response shape:

```json
{
  "roderHome": "/Users/pz/.roder",
  "runtimeDir": "/Users/pz/.roder/python/webwright",
  "python": "/Users/pz/.roder/python/webwright/venv/bin/python",
  "browser": "firefox",
  "dryRun": false,
  "installed": true,
  "steps": [
    {
      "label": "install Playwright browser",
      "command": [
        "/Users/pz/.roder/python/webwright/venv/bin/python",
        "-m",
        "playwright",
        "install",
        "firefox"
      ],
      "status": "completed",
      "stdoutTail": "",
      "stderrTail": ""
    }
  ],
  "message": "Webwright runtime installed"
}
```

Behavior:

- `webwright/setup` creates `~/.roder/python/webwright/venv` by default,
  installs the Playwright Python package, installs the selected browser
  (`firefox`, `chromium`, or `webkit`), and writes
  `~/.roder/python/webwright/setup.json`. If `RODER_CONFIG_DIR` or
  `RODER_DATA_DIR` is set, Roder uses that directory instead of `~/.roder`.
  Pass `dryRun: true` to return the exact setup command plan without executing
  processes. Pass `python` to choose the base Python used for `-m venv`.
- `webwright/prepare` writes `webwright.json`, `plan.md`, and
  `final_script.py` under a scoped `.roder/webwright/<task-id>/` workspace.
- `webwright/submit` submits executor `webwright.browser_task` and returns a
  normal task handle. Its dependency preflight uses `RODER_WEBWRIGHT_PYTHON`
  first, then the managed setup runtime, then system Python.
- `webwright/rerun` copies the root `final_script.py` into the next
  `final_runs/run_<n>/` directory and submits executor `process` with that run
  directory as cwd. If `python` is omitted, it uses the same managed runtime
  lookup as `webwright/submit`.
- `webwright/export` copies only shareable Webwright artifacts into a scoped
  export directory, redacts text-file secret lines, writes
  `webwright-export.json`, and excludes browser state, cookies, raw headers, and
  unrelated workspace files by default.
- `webwright/visualJudge` is disabled unless `enabled: true` is passed or
  `RODER_WEBWRIGHT_VISUAL_JUDGE=1` is set. It only calls the active inference
  provider when `providers/list` reports `capabilities.imageInput: true`;
  otherwise it writes a skipped record under `visual_judge/`.
- Visual judge prompts and provider responses are redacted and stored under the
  task workspace as `visual_judge/run_<n>.json`; they are not written to global
  logs.
- Artifact, latest-run, report, and verification methods return structured JSON
  derived from the workspace parser; clients should render these fields instead
  of parsing terminal output. `webwright/report` also includes `renderedText`,
  a redacted plain-text rendering of Task2UI sections for clients without a
  custom report renderer.
- All workspace paths are scoped to `workspaceRoot`, the runtime workspace, or
  the process cwd. Parent-component escapes are rejected.
- Setup rejects unsupported browsers and reports failed `venv`, `pip`, or
  Playwright install commands as JSON-RPC invalid-params errors with captured
  stderr tail in the error message.

### `processes/list`, `processes/get`, `processes/stop`, `processes/stopAll`, `processes/subscribe`

Purpose: inspect and control processes spawned by Roder. This surface only reports Roder-owned processes from `command/exec`, process-backed background tasks, and remote runner commands. It does not enumerate arbitrary host OS processes, and local OS PIDs are metadata only; clients must use `processId`.

List active processes:

```json
{
  "method": "processes/list",
  "params": { "includeCompleted": false }
}
```

Read one process and its retained output tail:

```json
{
  "method": "processes/get",
  "params": { "processId": "task-abc123", "outputBytes": 4096 }
}
```

Stop one process:

```json
{
  "method": "processes/stop",
  "params": { "processId": "task-abc123", "reason": "user requested stop" }
}
```

Stop all active stoppable processes:

```json
{
  "method": "processes/stopAll",
  "params": { "reason": "workspace cleanup" }
}
```

`processes/subscribe` returns these event kinds:

```json
{
  "subscribed": true,
  "eventKinds": [
    "process.started",
    "process.output",
    "process.exited",
    "process.stopping",
    "process.stopped",
    "process.failed"
  ]
}
```

Retention:

- `processes/list` returns active processes by default.
- Pass `includeCompleted: true` to include retained terminal descriptors.
- Completed descriptors and output tails are bounded by the process registry retention limits.

Remote runner semantics:

- Remote process descriptors include `runnerDestinationId` and `runnerSessionId`.
- Remote stops call the runner provider cancellation API through `cancel_command`.
- Remote stops never attempt to kill local host PIDs.

### `runners/list`

Purpose: Discover remote runner providers and current runner selection.

Request:

```json
{}
```

Response:

```json
{
  "active": null,
  "providers": [
    {
      "provider_id": "docker",
      "capabilities": {}
    }
  ]
}
```

### `runners/select`

Purpose: Select a remote runner destination.

Request:

```json
{
  "destination_id": "local-docker",
  "provider_id": "docker",
  "config": {},
  "manifest": {}
}
```

Response:

```json
{
  "active": {
    "destination_id": "local-docker",
    "provider_id": "docker",
    "state": "configured",
    "session_id": null
  }
}
```

Behavior:

- Defaults `provider_id` to `destination_id` when omitted.
- Validates the destination through the selected provider.
- Stores the runner destination on runtime state.

Errors:

- Unknown provider returns code `-32602`.
- Provider validation errors return code `-32602` with `data.details`.

### Runner utility methods

Purpose: Read or clear runner state.

Methods:

- `runners/session` returns the active runner destination.
- `runners/snapshot` currently returns `{ "snapshot": null }`.
- `runners/delete` clears the selected destination and returns
  `{ "deleted": true }`.
- `runners/ports` currently returns `{ "ports": [] }`.

### `team/start`

Purpose: Create an agent team.

Request:

```json
{
  "leadThreadId": "thread-123",
  "displayMode": "in_process",
  "members": [
    { "name": "Reviewer", "modelProvider": "openai", "model": "gpt-6-sol" }
  ]
}
```

Response:

```json
{
  "team": {
    "id": "team-123",
    "leadThreadId": "thread-123",
    "displayMode": "in_process",
    "members": [],
    "tasks": []
  }
}
```

Behavior:

- Defaults display mode through `AgentTeamDisplayMode::default()` when omitted.
- Emits `team/started`.

### Team member methods

Purpose: Manage team state and route messages to teammates.

Examples:

```json
{
  "method": "team/member/message",
  "params": {
    "teamId": "team-123",
    "memberId": "member-123",
    "text": "review this patch",
    "expectedTurnId": null
  }
}
```

```json
{
  "turnId": "turn-456"
}
```

A `team/read` mailbox entry includes its typed delivery intent:

```json
{
  "id": "message-123",
  "teamId": "team-123",
  "fromMemberId": "lead",
  "toMemberId": "member-123",
  "kind": "NEW_TASK",
  "text": "review this patch",
  "delivered": true,
  "timestamp": "2026-07-10T12:00:00Z"
}
```

Behavior:

- `team/list` applies optional `limit` and currently returns `nextCursor: null`.
- `team/read` returns `{ "team": null, "messages": [] }` for unknown teams.
- Persisted mailbox `kind` is `MESSAGE` for queue-only coordination,
  `NEW_TASK` for work that starts or steers a turn, and `FINAL_ANSWER` for a
  terminal child-to-parent result. Legacy entries without `kind` deserialize as
  `MESSAGE`.
- `team/member/start` returns the newly appended member.
- `team/member/message` starts an idle member turn or steers its active turn;
  model-facing queue-only messaging uses `send_message`, not this JSON-RPC
  method.
- `team/member/interrupt` returns whether a member turn was interrupted.
- `team/member/focus` validates the team and member and echoes
  `focusedMemberId`.
- `team/cleanup` delegates to runtime cleanup and honors `force`.
- `team/pane/focus` and `team/pane/cleanup` return method-not-found style code
  `-32601` with `data.supportedAlternative: "team/member/focus"` because split
  panes are TUI-local.

### Subagent traces

Purpose: Read subagent trace summaries and paged trace deltas from persisted
thread events.

Examples:

```json
{
  "method": "turn/subagentTraces/list",
  "params": {
    "threadId": "thread-123",
    "turnId": "turn-123"
  }
}
```

```json
{
  "method": "turn/subagentTrace/read",
  "params": {
    "threadId": "thread-123",
    "traceId": "trace-123",
    "offset": 0,
    "limit": 100
  }
}
```

Behavior:

- Missing threads return empty trace lists or empty event pages.
- Read defaults to `limit: 100`; limit is clamped to at least 1.
- `nextOffset` is present only when more events remain.

### Plan review methods

Purpose: Read and mutate plan review artifacts.

Examples:

```json
{
  "method": "plan/review/comment",
  "params": {
    "threadId": "thread-123",
    "reviewId": "review-123",
    "anchor": { "kind": "summary" },
    "body": "Please include tests."
  }
}
```

Behavior:

- `plan/review/read` returns `{ "review": null }` for unknown reviews.
- `comment` and `rewrite` emit runtime events and steer the review's turn with
  a synthesized message.
- `approve` and `reject` emit runtime events.
- Unknown review ids for mutating methods return code `-32602`.

### Code review methods

Purpose: Run a read-only reviewer over a change and hand its structured
findings to a review publisher. Full feature guide: `docs/review.md`.

#### `review/start`

Purpose: Review a diff on a detached, read-only child of `threadId` and emit
structured findings.

Request:

```json
{
  "method": "review/start",
  "params": {
    "threadId": "thread-123",
    "target": { "kind": "baseBranch", "branch": "main" },
    "delivery": "detached"
  }
}
```

Response (detached):

```json
{
  "turnId": "turn-9f2c",
  "reviewId": "1f0c5b2e-3a44-4f2e-9c1a-1b1f0f2d0a11",
  "reviewThreadId": "thread-124"
}
```

`target` defaults to `{ "kind": "uncommittedChanges" }` and accepts:

```json
{ "kind": "uncommittedChanges" }
{ "kind": "baseBranch", "branch": "main" }
{ "kind": "commit", "sha": "9f2c1ab", "title": "Add retry backoff" }
{ "kind": "custom", "instructions": "focus on the retry loop" }
```

`delivery` is `"inline"` (default) or `"detached"`. Inline delivery blocks
until the review finishes and adds `output` to the result; detached delivery
returns as soon as the review turn is admitted and leaves `output` unset, so
the caller reads the findings from `review/completed`. The TUI always uses
`"detached"` to keep the composer responsive.

Inline result:

```json
{
  "turnId": "turn-9f2c",
  "reviewId": "1f0c5b2e-3a44-4f2e-9c1a-1b1f0f2d0a11",
  "reviewThreadId": "thread-124",
  "output": {
    "findings": [
      {
        "title": "[P1] Retry loop never resets the backoff",
        "body": "Markdown explaining why this is a problem.",
        "confidenceScore": 0.82,
        "priority": "p1",
        "codeLocation": {
          "absoluteFilePath": "/Users/me/project/crates/runner/src/retry.rs",
          "lineRange": { "start": 120, "end": 124 }
        }
      }
    ],
    "overallCorrectness": "patch is incorrect",
    "overallExplanation": "The backoff never resets between attempts.",
    "overallConfidenceScore": 0.82
  }
}
```

Behavior:

- The review runs as one turn on a new thread whose `rootId` is `threadId`,
  with the review rubric replacing the system prompt and a read-only tool
  allowlist (`read_file`, `list_files`, `grep`, `glob`, `shell`). No write,
  patch, process, or agent-spawning tool is reachable, and the global policy
  mode is never modified.
- `turnId` identifies the turn inside `reviewThreadId`, not a turn on the
  requesting thread.
- When the review completes, a synthetic user message and a rendered summary
  are appended to the **requesting** thread's transcript.
- Completed reviews are retained in memory (most recent 64) so `review/publish`
  can resolve them by `reviewId`. They do not survive an app-server restart.
- `publish` (a `ReviewDestination`) publishes as soon as the review completes
  and adds `published` to the result. It is only honoured for `"inline"`
  delivery.
- Emits `review/started`, then `review/completed` or `review/failed`.

Errors:

- `-32602` when `threadId` is unknown, or when `publish` is combined with
  `"detached"` delivery.
- `-32603` when the requesting thread already has an active turn, when no
  version control provider claims the workspace, or when the review turn
  fails. A failed review also emits `review/failed`.

#### `review/publish`

Purpose: Submit a completed review's findings through an installed publisher.

Request:

```json
{
  "method": "review/publish",
  "params": {
    "reviewId": "1f0c5b2e-3a44-4f2e-9c1a-1b1f0f2d0a11",
    "publisherId": "github",
    "findingIndexes": [0, 2],
    "destination": { "target": "RoderAI/roder#38" },
    "dryRun": true
  }
}
```

Response:

```json
{
  "publisherId": "github",
  "url": "https://github.com/RoderAI/roder/pull/38",
  "publishedFindings": 1,
  "skipped": [
    {
      "findingIndex": 2,
      "reason": "crates/roder-core/src/runtime.rs:900 is outside the pull request diff hunks"
    }
  ],
  "payloadPreview": { "commit_id": "f11326ad", "event": "COMMENT", "comments": [] }
}
```

Behavior:

- `findingIndexes` are indexes into the review's `findings` in report order;
  omit to publish all of them.
- `publisherId` overrides `destination.publisherId`. When neither is given the
  server falls back to `[review].default_publisher`, then to the only installed
  publisher.
- `destination` is free-form (`{ publisherId, target, options }`); each
  publisher interprets `target` and `options`. The GitHub publisher accepts
  `owner/repo#123`, `owner/repo/123`, or a pull request URL, and autodetects
  the pull request for the current branch when `target` is omitted.
- `dryRun: true` returns the exact request body in `payloadPreview` and
  performs no remote write.
- Findings a publisher cannot anchor are reported in `skipped` rather than
  failing the call; the GitHub publisher moves them into the review summary
  body. `publishedFindings` counts anchored inline comments only, so
  `publishedFindings + skipped.length` equals the number of findings submitted.
- Emits `review/published`, including for dry runs (`dryRun: true` in the
  payload).

Errors:

- `-32602` when `reviewId` is not in this session's history, when a
  `findingIndexes` entry is out of range, when the named publisher is not
  installed, when several publishers are installed and none was named, or when
  no publisher is installed at all.
- `-32603` when the publisher itself fails: an unresolvable destination, a
  missing token or `gh` binary, or a remote rejection. GitHub's `errors[]` are
  surfaced verbatim in the message.

#### `review/publishers/list`

Purpose: Discover which review publishers are installed and what they support.

Request:

```json
{ "method": "review/publishers/list", "params": {} }
```

Response:

```json
{
  "publishers": [
    {
      "id": "github",
      "displayName": "GitHub pull request review",
      "capabilities": {
        "inlineComments": true,
        "summaryBody": true,
        "autodetectDestination": true,
        "dryRun": true
      }
    }
  ]
}
```

Behavior:

- Read-only. Returns every registered publisher regardless of whether it is
  currently configured; an unconfigured publisher reports its own precise error
  at publish time rather than disappearing from this list.
- `publishers` is empty when no publisher extension is installed.

### Hunk methods

Purpose: List, read, and rollback recorded file hunks.

Examples:

```json
{
  "method": "hunk/list",
  "params": {
    "threadId": "thread-123",
    "turnId": "turn-123",
    "reviewId": "review-123"
  }
}
```

```json
{
  "method": "hunk/rollback",
  "params": {
    "threadId": "thread-123",
    "hunkId": "hunk-123",
    "confirmed": true
  }
}
```

Behavior:

- `hunk/list` can filter by `turnId` and `reviewId`.
- `hunk/read` pages diff output with default limit 100 and minimum limit 1.
- `hunk/rollback` first emits `hunk/rollbackRequested`, then emits
  `hunk/rollbackCompleted`.
- Rollback requires `confirmed: true` and a recorded reverse patch.
- A successful rollback returns `{ "rolledBack": true }`; failures return
  `{ "rolledBack": false, "error": "..." }`.

### Workspace observed change methods

Purpose: List file-level workspace changes observed after shell/exec tools.

Examples:

```json
{
  "method": "workspace/changes/list",
  "params": {
    "threadId": "thread-123",
    "turnId": "turn-123"
  }
}
```

Behavior:

- `workspace/changes/list` can filter by `turnId`.
- Observed changes are VCS-reconciled file summaries, not exact structured
  hunks. The review panel can read current changed content through `vcs/changes/read`.
- New observed changes emit `workspace/changeObserved`.

### VCS change review methods

Purpose: Inspect the active version-control provider without mutating files.

Examples:

```json
{
  "method": "vcs/changes/list",
  "params": {
    "workspaceId": "ws_abc123",
    "rootId": "root_abc123",
    "limit": 500
  }
}
```

```json
{
  "method": "vcs/changes/read",
  "params": {
    "workspaceId": "ws_abc123",
    "rootId": "root_abc123",
    "path": "src/app.rs",
    "area": "unstaged",
    "ignoreWhitespace": true,
    "offset": 0,
    "limit": 400
  }
}
```

Behavior:

- `vcs/status` returns provider identity, workspace root, active line of work,
  base information when known, and capability metadata.
- VCS methods operate on a registered workspace root. `workspaceId` is required;
  `rootId` is optional and defaults to the workspace default root. Raw absolute
  `workspace` paths are not canonical VCS inputs.
- Provider resolution uses the selected root path, so multi-root projects review
  one root at a time.
- `vcs/changes/list` returns provider status, changed files, totals, and whether
  the file list was truncated.
- The bundled git provider compares the merge-base of the resolved base with the
  current working tree, including committed, staged, unstaged, and untracked
  changes.
- `vcs/changes/read` validates provider-relative paths and returns paged changed
  content for one changed file. When `area` is omitted, it returns the full
  branch delta. When `area` is provided, providers may return just that file's
  `committed`, `staged`, `unstaged`, or `untracked` content.
- `ignoreWhitespace` defaults to `false`; when set, providers may suppress
  whitespace-only changes in the returned diff.
- Mutating calls such as `vcs/snapshot/create`, `vcs/restore`,
  `vcs/select`, `vcs/lines/switch`, and `vcs/sync` are checked by the
  app-server policy gate before execution. If approval is required, the request
  waits for the normal `thread/approvalRequested` / `thread/resolve_approval`
  flow and continues only when approved.
- Mutating calls should also be gated by capability data before invocation.
  Unsupported operations return provider-aware JSON-RPC errors. Provider-native
  extras are represented in capability metadata rather than a separate
  discovery endpoint.

### Workflow import methods

Purpose: Scan, preview, enable, ignore, refresh, and remove workflow imports for
AGENTS.md, skills, MCP, hooks, commands, and plugin-like artifacts.

Examples:

```json
{
  "method": "workflow/scan",
  "params": {
    "workspace": "/Users/pz/w/roder",
    "includeUser": true
  }
}
```

```json
{
  "method": "workflow/enable",
  "params": {
    "workspace": "/Users/pz/w/roder",
    "itemId": "skill:roder-app-server-docs",
    "approveSideEffects": true
  }
}
```

Behavior:

- When `workspace` is omitted, the handler uses runtime workspace then process
  cwd.
- `includeUser: true` also scans `~/.roder`, `~/.agents`, and installed
  marketplace plugin cache markers from `RODER_MARKETPLACES_PATH` or
  `~/.roder/marketplaces.json`.
- Installed marketplace plugins are returned as source-attributed
  `sourceType: "plugin"` items with `variantKey`, `marketplaceId`, `pluginId`,
  `identityKey`, `installPath`, and redacted manifest preview data. MCP,
  hooks, apps, LSP, npm, script, and binary hints set `approvalRequired: true`.
- `enable`, `ignore`, and `remove` persist decisions to
  `~/.roder/workflow-imports.json` unless overridden by
  `RODER_WORKFLOW_IMPORTS_PATH`.
- Enabling an item that requires approval without `approveSideEffects` returns
  code `-32040` with `itemId`, `source`, and `risk` in `data`.

### Automation methods

Purpose: Manage app-server scheduled Roder runs, inspect scheduler ownership,
and read run history. See `docs/app-server/automations.md` for the full
method, config, scheduler, lease-recovery, and client-integration reference.

Example status request:

```json
{
  "method": "automations/status",
  "params": {}
}
```

Example status response:

```json
{
  "schedulerEnabled": false,
  "readApiEnabled": true,
  "serverId": "desktop-main",
  "serverRole": "desktop",
  "storePath": "/Users/example/.roder/automations.sqlite3",
  "activeRuns": 0,
  "dueCount": 0,
  "leasedCount": 0
}
```

Behavior:

- Scheduling is disabled by default. App clients may enable scheduler
  ownership for their app-server process; ordinary TUI-local app servers should
  remain scheduler-disabled unless explicitly requested.
- Disabled scheduler instances can still serve read/manage APIs when
  `readApiEnabled` is true.
- `automations/runNow` uses the same lease, task, thread, turn, event, and run
  audit path as scheduled occurrences.
- Missed runs are represented either as due runs according to catch-up policy or
  as `skipped` run records with `skipReason`.
- Failed runs record `error`; interactive approval or user-input waits also
  emit `automations/needsInput`.

### Plugin marketplace methods

Purpose: Manage Claude, Cursor, Codex, and local plugin marketplace metadata,
search de-duplicated plugin entries, preview plugin installs, and record local
installed plugin variants.

Marketplace state is persisted under `~/.roder/marketplaces.json` unless
`RODER_MARKETPLACES_PATH` is set. Plugin cache markers are written under
`~/.roder/plugins/cache` unless `RODER_MARKETPLACE_CACHE_DIR` is set. Remote
marketplace source checkouts and downloaded JSON catalogs are cached under
`~/.roder/marketplaces/cache` unless `RODER_MARKETPLACE_SOURCE_CACHE_DIR` is
set. Tests and offline fixture runs can map GitHub shorthand sources through
`RODER_MARKETPLACE_GITHUB_FIXTURE_DIR`.

#### `marketplaces/list`

Purpose: List configured marketplace descriptors, including baked-in defaults.

Request:

```json
{}
```

Response:

```json
{
  "marketplaces": [
    {
      "id": "cursor-plugins",
      "kind": "cursor",
      "displayName": "Cursor Marketplace",
      "source": {
        "kind": "github",
        "repo": "cursor/plugins",
        "catalogPath": ".cursor-plugin/marketplace.json"
      },
      "homepage": "https://cursor.com/en-US/marketplace",
      "isDefault": true,
      "enabled": true,
      "state": "bakedIn"
    }
  ]
}
```

Behavior:

- Always merges the baked-in Claude, Cursor, and Codex marketplace descriptors
  into the loaded store.
- Does not refresh remote or local catalogs.
- `state` is one of `bakedIn`, `installed`, `refreshed`, `disabled`, or
  `removedByUser`.

Errors:

- Returns code `-32000` if the marketplace store cannot be read or parsed.

#### `marketplaces/install_default`

Purpose: Register one or more baked-in default marketplace descriptors.

Request:

```json
{
  "selection": "all"
}
```

Response:

```json
{
  "marketplaces": [
    {
      "id": "claude-plugins-official",
      "kind": "claude",
      "displayName": "Claude Plugins Official",
      "source": {
        "kind": "github",
        "repo": "anthropics/claude-plugins-official",
        "catalogPath": ".claude-plugin/marketplace.json"
      },
      "isDefault": true,
      "enabled": true,
      "state": "installed"
    }
  ]
}
```

Behavior:

- `selection` accepts `none`, `anthropic`, `cursor`, `codex`, and `all`.
- This registers marketplace descriptors only; it does not install every plugin
  in those catalogs.
- Re-running the method is idempotent and updates matching descriptors instead
  of duplicating them.
- The current implementation records default GitHub-backed descriptors. It does
  not fetch their remote catalogs during default installation.

Errors:

- Invalid `selection` values fail JSON deserialization and return code
  `-32602`.
- Store write failures return code `-32000`.

#### `marketplaces/add`

Purpose: Add a custom marketplace descriptor.

Request:

```json
{
  "id": "local-cursor",
  "kind": "cursor",
  "displayName": "Local Cursor",
  "source": {
    "kind": "localPath",
    "path": "/Users/pz/plugins/cursor"
  }
}
```

GitHub shorthand source:

```json
{
  "id": "team-plugins",
  "kind": "claude",
  "displayName": "Team Plugins",
  "source": {
    "kind": "github",
    "repo": "example/plugins",
    "refName": "main",
    "catalogPath": ".claude-plugin/marketplace.json"
  }
}
```

Git URL and direct HTTP JSON sources use:

```json
{
  "id": "remote-json",
  "kind": "cursor",
  "displayName": "Remote JSON",
  "source": {
    "kind": "httpJson",
    "url": "https://example.test/marketplace.json"
  }
}
```

Response:

```json
{
  "marketplace": {
    "id": "local-cursor",
    "kind": "cursor",
    "displayName": "Local Cursor",
    "source": {
      "kind": "localPath",
      "path": "/Users/pz/plugins/cursor"
    },
    "isDefault": false,
    "enabled": true,
    "state": "installed"
  }
}
```

Behavior:

- `id` must be a lowercase slug starting and ending with an ASCII letter or
  number. Interior `-` and `.` are allowed.
- `kind` is optional. When omitted, the server infers it from local catalog
  markers or remote source hints. Local paths are inspected immediately.
- Explicit `kind` values are `claude`, `cursor`, `codex`, `roder`, or
  `custom`.
- `source.kind` is `localPath`, `github`, `git`, or `httpJson`.
- GitHub `repo` must be `owner/repo`; optional `catalogPath` and `pluginRoot`
  must be relative and must not contain `..`.
- Git and HTTP JSON sources require supported URL schemes. Git accepts
  `https://`, `ssh://`, `git@`, and `file://`; HTTP JSON accepts `https://`,
  `http://`, and `file://`.
- Local `source.path` values must exist when the request is handled.
- GitHub shorthand sources resolve as `https://github.com/{repo}.git` during
  refresh unless `RODER_MARKETPLACE_GITHUB_FIXTURE_DIR` contains a matching
  fixture path.
- Git URL sources are cloned into the marketplace source cache. `refName`
  checks out a branch, tag, or commit after clone/fetch.
- HTTP JSON sources are fetched into the source cache as `marketplace.json`.
  `file://` URLs are supported for tests and offline fixtures.
- Existing marketplace records with the same `id` are rejected to avoid
  ambiguous custom marketplace ids.

Errors:

- Invalid ids, duplicate ids, unsafe source fields, unsupported source schemes,
  or missing local paths return code `-32602`.
- Store read/write failures return code `-32000`.
- Remote clone/fetch/download failures are reported by `marketplaces/refresh`
  as code `-32000`; `marketplaces/add` records the descriptor even when a
  remote source is temporarily unavailable.

#### `marketplaces/remove`

Purpose: Remove one configured marketplace descriptor.

Request:

```json
{
  "marketplaceId": "local-cursor"
}
```

Response:

```json
{
  "removed": true
}
```

Behavior:

- Custom marketplaces are removed from marketplace state.
- Baked-in default marketplaces are retained for discovery, but set to
  `enabled: false` and `state: "removedByUser"`.
- Returns `removed: false` when no matching marketplace id exists.
- Removing a marketplace does not remove installed plugin records that were
  installed from that marketplace.

Errors:

- Store read/write failures return code `-32000`.

#### `marketplaces/refresh`

Purpose: Read a marketplace catalog and return normalized plugin entries.

Request:

```json
{
  "marketplaceId": "local-cursor"
}
```

Response:

```json
{
  "marketplace": {
    "id": "local-cursor",
    "kind": "cursor",
    "displayName": "Local Cursor",
    "source": {
      "kind": "localPath",
      "path": "/Users/pz/plugins/cursor"
    },
    "enabled": true,
    "state": "refreshed",
    "lastRefreshedAt": "2026-05-18T18:00:00Z",
    "contentHash": "a275f0a3080931b1..."
  },
  "plugins": [
    {
      "marketplaceId": "local-cursor",
      "pluginId": "repo-tools",
      "displayName": "Repo Tools",
      "kind": "cursor",
      "source": {
        "kind": "marketplacePath",
        "marketplace_id": "local-cursor",
        "path": "Repo Tools"
      },
      "identityKey": {
        "canonicalSlug": "repo-tools",
        "normalizedName": "repo-tools"
      },
      "tags": ["repo"],
      "componentHints": {
        "skills": true,
        "commands": false,
        "agents": false,
        "mcpServers": false,
        "hooks": false,
        "apps": false,
        "lspServers": false,
        "rules": false,
        "assets": false
      },
      "capabilityHints": [],
      "risk": "passive",
      "rawManifest": {
        "id": "repo-tools",
        "name": "Repo Tools"
      }
    }
  ]
}
```

Behavior:

- Local Claude marketplaces read `.claude-plugin/marketplace.json`.
- Local Cursor marketplaces read `.cursor-plugin/marketplace.json`.
- Local Codex marketplaces scan plugin directories for
  `.codex-plugin/plugin.json`.
- GitHub and git URL marketplaces are cloned or fetched into the source cache
  before reading their catalog.
- Direct HTTP JSON marketplaces download the JSON into the source cache before
  normalization.
- The marketplace record is updated to `state: "refreshed"` with
  `lastRefreshedAt` and `contentHash`.

Errors:

- Unknown marketplace ids, unsupported source resolution, missing catalog files,
  invalid JSON, and normalization failures return code `-32000`.

#### `marketplaces/search`

Purpose: Search installed/refreshed local marketplaces and return de-duplicated
plugin rows.

Request:

```json
{
  "query": "repo"
}
```

Response:

```json
{
  "plugins": [
    {
      "identityKey": {
        "canonicalSlug": "repo-tools",
        "normalizedName": "repo-tools"
      },
      "displayName": "Repo Tools",
      "description": "Repository helper skills",
      "variants": [
        {
          "marketplaceId": "local-cursor",
          "pluginId": "repo-tools",
          "kind": "cursor",
          "source": {
            "kind": "marketplacePath",
            "marketplace_id": "local-cursor",
            "path": "Repo Tools"
          },
          "homepage": "https://example.com/repo-tools",
          "componentHints": {
            "skills": true,
            "commands": false,
            "agents": false,
            "mcpServers": false,
            "hooks": false,
            "apps": false,
            "lspServers": false,
            "rules": false,
            "assets": false
          },
          "capabilityHints": [],
          "risk": "passive"
        }
      ],
      "relatedCandidates": [],
      "recommendedVariantKey": "local-cursor:repo-tools",
      "installedVariants": []
    }
  ]
}
```

Behavior:

- Omit `query` or pass an empty string to return every searchable plugin.
- Search matches plugin id, display name, description, and tags.
- Results are de-duplicated by strong identity signals: repository, homepage
  plus normalized name, or provider-local slug.
- Weak name-only matches remain separate rows and appear in `relatedCandidates`
  instead of being merged.
- `recommendedVariantKey` is the default provider ordering choice for clients
  that want a one-click install; clients can still install a selected variant
  or call `plugins/install_all_variants` for every provider copy.
- Each variant includes source, optional homepage, component hints, capability
  hints, and risk so clients can show an install preview before activation.
- Baked-in default descriptors are skipped until installed/refreshed and
  resolvable locally. Remote descriptor fetch is not implicit.

Errors:

- Store read failures, catalog parse failures, and normalization failures return
  code `-32000`.

#### `marketplaces/plugin`

Purpose: Return one normalized plugin variant by marketplace id and plugin id.

Request:

```json
{
  "marketplaceId": "local-cursor",
  "pluginId": "repo-tools"
}
```

Response:

```json
{
  "plugin": {
    "marketplaceId": "local-cursor",
    "pluginId": "repo-tools",
    "displayName": "Repo Tools",
    "kind": "cursor",
    "source": {
      "kind": "marketplacePath",
      "marketplace_id": "local-cursor",
      "path": "Repo Tools"
    },
    "identityKey": {
      "canonicalSlug": "repo-tools",
      "normalizedName": "repo-tools"
    },
    "tags": [],
    "componentHints": {
      "skills": true,
      "commands": false,
      "agents": false,
      "mcpServers": false,
      "hooks": false,
      "apps": false,
      "lspServers": false,
      "rules": false,
      "assets": false
    },
    "capabilityHints": [],
    "risk": "passive",
    "rawManifest": {}
  }
}
```

Behavior:

- Returns `{ "plugin": null }` when the marketplace can be read but no matching
  plugin exists.

Errors:

- Store, catalog, and normalization failures return code `-32000`.

#### `plugins/preview_install`

Purpose: Return install metadata and risk/component hints for a plugin variant
without recording an install.

Request:

```json
{
  "marketplaceId": "local-cursor",
  "pluginId": "repo-tools"
}
```

Response:

```json
{
  "preview": {
    "marketplaceId": "local-cursor",
    "pluginId": "repo-tools",
    "displayName": "Repo Tools",
    "identityKey": {
      "canonicalSlug": "repo-tools",
      "normalizedName": "repo-tools"
    },
    "source": {
      "kind": "marketplacePath",
      "marketplace_id": "local-cursor",
      "path": "Repo Tools"
    },
    "componentHints": {
      "skills": true,
      "commands": false,
      "agents": false,
      "mcpServers": false,
      "hooks": false,
      "apps": false,
      "lspServers": false,
      "rules": false,
      "assets": false
    },
    "capabilityHints": [],
    "risk": "passive",
    "rawManifest": {}
  }
}
```

Behavior:

- Does not execute package scripts, hooks, MCP servers, apps, or other
  plugin-provided commands.
- Preview currently reflects normalized catalog metadata and raw manifest data;
  it does not activate workflow imports.

Errors:

- Missing plugins return code `-32004` with message `plugin not found`.
- Store, catalog, and normalization failures return code `-32000`.

#### `plugins/install`

Purpose: Record one installed marketplace plugin variant in the local plugin
cache.

Request:

```json
{
  "marketplaceId": "local-cursor",
  "pluginId": "repo-tools"
}
```

Response:

```json
{
  "plugin": {
    "marketplaceId": "local-cursor",
    "pluginId": "repo-tools",
    "identityKey": {
      "canonicalSlug": "repo-tools",
      "normalizedName": "repo-tools"
    },
    "variantKey": "local-cursor:repo-tools",
    "installPath": "/Users/pz/.roder/plugins/cache/local-cursor/repo-tools/a275f0a3080931b1",
    "contentHash": "a275f0a3080931b1...",
    "state": "installed",
    "installedAt": "2026-05-18T18:00:00Z"
  }
}
```

Behavior:

- Records the installed variant separately from workflow import decisions.
- Reinstalling the same `marketplaceId` and `pluginId` replaces the installed
  record for the same `variantKey`.
- Writes a cache marker under the configured marketplace cache dir.
- Does not execute plugin-provided code and does not enable plugin components.

Errors:

- Missing plugins return code `-32004` with message `plugin not found`.
- Store, catalog, cache, and normalization failures return code `-32000`.

#### `plugins/install_all_variants`

Purpose: Install every marketplace variant in the same de-duplicated plugin
group as a selected seed plugin.

Request:

```json
{
  "marketplaceId": "local-cursor",
  "pluginId": "repo-tools"
}
```

Response:

```json
{
  "plugins": [
    {
      "marketplaceId": "local-cursor",
      "pluginId": "repo-tools",
      "identityKey": {
        "canonicalSlug": "repo-tools",
        "normalizedName": "repo-tools"
      },
      "variantKey": "local-cursor:repo-tools",
      "installPath": "/Users/pz/.roder/plugins/cache/local-cursor/repo-tools/a275f0a3080931b1",
      "contentHash": "a275f0a3080931b1...",
      "state": "installed",
      "installedAt": "2026-05-18T18:00:00Z"
    },
    {
      "marketplaceId": "local-claude",
      "pluginId": "repo-tools-claude",
      "identityKey": {
        "canonicalSlug": "repo-tools",
        "normalizedName": "repo-tools"
      },
      "variantKey": "local-claude:repo-tools-claude",
      "installPath": "/Users/pz/.roder/plugins/cache/local-claude/repo-tools-claude/6ac3f4c6936e",
      "contentHash": "6ac3f4c6936e...",
      "state": "installed",
      "installedAt": "2026-05-18T18:00:00Z"
    }
  ]
}
```

Behavior:

- The selected `marketplaceId` and `pluginId` identify a seed variant.
- The server rebuilds searchable marketplace entries, de-duplicates them by
  identity key, then installs every variant in the seed's de-duped group.
- Existing installed records with the same `variantKey` are replaced
  idempotently.
- Like `plugins/install`, this records cache state only; it does not enable
  workflow imports or execute plugin-provided code.

Errors:

- Missing seed plugins return code `-32004` with message `plugin not found`.
- Store, catalog, cache, and normalization failures return code `-32000`.

#### `plugins/list_installed`

Purpose: List installed marketplace plugin variant records.

Request:

```json
{}
```

Response:

```json
{
  "plugins": [
    {
      "marketplaceId": "local-cursor",
      "pluginId": "repo-tools",
      "identityKey": {
        "canonicalSlug": "repo-tools",
        "normalizedName": "repo-tools"
      },
      "variantKey": "local-cursor:repo-tools",
      "installPath": "/Users/pz/.roder/plugins/cache/local-cursor/repo-tools/a275f0a3080931b1",
      "contentHash": "a275f0a3080931b1...",
      "state": "installed",
      "installedAt": "2026-05-18T18:00:00Z"
    }
  ]
}
```

Errors:

- Store read failures return code `-32000`.

#### `plugins/disable`

Purpose: Mark one installed plugin variant disabled while preserving its record.

Request:

```json
{
  "variantKey": "local-cursor:repo-tools"
}
```

Response:

```json
{
  "plugin": {
    "marketplaceId": "local-cursor",
    "pluginId": "repo-tools",
    "identityKey": {
      "canonicalSlug": "repo-tools",
      "normalizedName": "repo-tools"
    },
    "variantKey": "local-cursor:repo-tools",
    "installPath": "/Users/pz/.roder/plugins/cache/local-cursor/repo-tools/a275f0a3080931b1",
    "contentHash": "a275f0a3080931b1...",
    "state": "disabled",
    "installedAt": "2026-05-18T18:00:00Z"
  }
}
```

Behavior:

- Returns the updated plugin record when the `variantKey` exists.
- Returns `{ "plugin": null }` when no matching installed variant exists.
- Does not delete cache markers or remove marketplace entries.

Errors:

- Store read/write failures return code `-32000`.

#### `plugins/uninstall`

Purpose: Remove one installed plugin variant record.

Request:

```json
{
  "variantKey": "local-cursor:repo-tools"
}
```

Response:

```json
{
  "removed": true
}
```

Behavior:

- Removes only the installed plugin record from marketplace state.
- Does not delete unrelated user data.
- Returns `removed: false` when no matching `variantKey` exists.

Errors:

- Store read/write failures return code `-32000`.

### Media methods

Purpose: Manage terminal media artifacts and turn attachments.

Examples:

```json
{
  "method": "media/list",
  "params": {
    "threadId": "thread-123",
    "kind": "image"
  }
}
```

```json
{
  "method": "media/read",
  "params": {
    "artifactId": "artifact-123",
    "maxBytes": 1048576
  }
}
```

Behavior:

- `media/list` currently filters by `kind`; `threadId` is accepted by the DTO
  but not used by the handler.
- `media/read` returns artifact metadata plus `bytesBase64`.
- `media/thumbnail` returns a `MediaPreview`.
- `media/delete` emits `media/artifactDeleted` when deletion succeeds.
- `media/attachToTurn` returns a `MediaAttachment` and an `InputImage` only for
  image artifacts.
- The media store root comes from `[media].artifacts_dir` config,
  `RODER_MEDIA_ARTIFACT_DIR`, or the default media artifact directory. Default
  max read size is 10 MiB.

### Media image generation methods

Purpose: List image generation providers/models and generate images directly
through the provider-neutral media service. Generated images are always
persisted as Roder-owned media artifacts before they are returned.

Examples:

```json
{
  "method": "media/image/providers/list",
  "params": null
}
```

Response:

```json
{
  "defaultProvider": "",
  "defaultModel": "",
  "providers": [
    {
      "id": "openai",
      "displayName": "OpenAI GPT Image",
      "supportsImages": true,
      "supportsVideos": false,
      "configured": true,
      "defaultModel": "gpt-image-2.6-flare",
      "imageModels": [
        {
          "id": "gpt-image-2.6-flare",
          "displayName": "GPT Image 2.6 Flare",
          "provider": "openai",
          "isDefault": true,
          "legacy": false,
          "supportsEdit": true,
          "supportsMultipleOutputs": true,
          "supportedSizes": ["auto", "1024x1024", "1536x1024", "1024x1536"],
          "supportsTransparentBackground": true,
          "supportsPartialImages": false
        }
      ]
    }
  ]
}
```

```json
{
  "method": "media/image/generate",
  "params": {
    "prompt": "A polished product hero image",
    "provider": "google",
    "model": "gemini-3-pro-image",
    "aspectRatio": "16:9",
    "imageSize": "2K",
    "threadId": "thread-123"
  }
}
```

Response:

```json
{
  "response": {
    "provider": "google",
    "model": "gemini-3-pro-image",
    "outputs": [
      {
        "artifact": {
          "id": "media-7f9d...",
          "kind": "image",
          "mimeType": "image/png",
          "byteSize": 1492330,
          "provider": "google",
          "storePath": "/home/user/.roder/artifacts/media-7f9d....png",
          "generation": {
            "provider": "google",
            "model": "gemini-3-pro-image",
            "watermark": "synthid"
          },
          "roderOwned": true
        },
        "preview": {
          "artifactId": "media-7f9d...",
          "strategy": "thumbnail",
          "fallbackLabel": "google image/png (1492330 bytes)"
        }
      }
    ],
    "providerResponseId": "resp-google-1",
    "usage": { "inputTokens": 12, "outputTokens": 1290, "totalTokens": 1302 },
    "watermark": "synthid"
  }
}
```

Behavior:

- `media/image/providers/list` returns every installed media generator,
  including the deterministic offline `fake` provider, plus the configured
  default provider id. `configured` reflects whether the provider has the
  credentials it needs; listings never include secrets.
- `media/image/generate` accepts the canonical provider-neutral request
  (flattened into `params`) with optional `provider`, `model`, `action`
  (`auto` | `generate` | `edit`), `inputArtifacts` (artifact ids resolved into
  inline images before the provider call), `count`, `aspectRatio`, `size`,
  `imageSize`, `quality`, `outputFormat`, `background`, `outputCompression`,
  `moderation`, and bounded `providerOptions`.
- `defaultProvider` and `defaultModel` are empty until a default is chosen with
  `settings/set_image_model` or `[media.image_generation]`. Without a default, generation requires an explicit `provider`.
  Select `fake` only for offline tests; it returns a transparent pixel.
- Each generated output is written to the media artifact store first, then
  `media/artifactCreated` and `media/previewReady` notifications are emitted
  (with `threadId` from params, or empty for unscoped generations; `turnId` is
  empty for direct generations).
- Unsupported provider/model option combinations (for example `imageSize` on
  `gemini-2.5-flash-image`, or `aspectRatio` on OpenAI models) fail with code
  `-32000` before any network call.
- Missing provider credentials fail at call time with an actionable message
  naming the env var (`OPENAI_API_KEY`, `GEMINI_API_KEY`/`GEMINI_API_TOKEN`);
  auth failures from providers are redacted and never echo response bodies.
- Partial-image streaming is not implemented yet: requests that set
  `partialImages` are rejected by the first-party providers, and no partial
  artifacts are ever stored.
- Cancellation follows standard JSON-RPC request handling; there is no
  provider-side cancellation, and only fully generated images are persisted.

### Context artifact methods

Purpose: Inspect file-backed dynamic context without giving clients direct
filesystem paths.

List request:

```json
{
  "threadId": "app-server",
  "kind": "command_stdout",
  "limit": 50
}
```

List response:

```json
{
  "artifacts": [
    {
      "id": "artifact-123",
      "kind": "command_stdout",
      "threadId": "app-server",
      "turnId": "process-123",
      "byteCount": 2097152,
      "lineCount": 1200,
      "sourceToolId": "process-123",
      "label": "stdout",
      "createdAt": "2026-05-20T18:00:00Z"
    }
  ]
}
```

Read request:

```json
{
  "threadId": "app-server",
  "artifactId": "artifact-123",
  "startLine": 200,
  "limit": 50
}
```

Read response:

```json
{
  "page": {
    "artifact": {
      "id": "artifact-123",
      "kind": "command_stdout",
      "threadId": "app-server",
      "turnId": "process-123",
      "byteCount": 2097152,
      "lineCount": 1200,
      "sourceToolId": "process-123",
      "label": "stdout",
      "createdAt": "2026-05-20T18:00:00Z"
    },
    "text": "  200: build output",
    "startLine": 200,
    "limit": 50,
    "shown": 50,
    "totalLines": 1200,
    "nextStartLine": 250,
    "truncated": true
  }
}
```

Grep request:

```json
{
  "threadId": "app-server",
  "artifactId": "artifact-123",
  "query": "RECOVERY_TOKEN",
  "offset": 0,
  "limit": 20
}
```

Tail request:

```json
{
  "threadId": "app-server",
  "artifactId": "artifact-123",
  "lines": 100
}
```

Delete request:

```json
{
  "threadId": "app-server",
  "artifactId": "artifact-123"
}
```

Delete response:

```json
{
  "deleted": true
}
```

Behavior:

- `kind` accepts `tool_output`, `command_stdout`, `command_stderr`,
  `terminal_transcript`, `chat_history`, `compaction_source`, and
  `context_provider_dump`.
- `artifact/read`, `artifact/grep`, and `artifact/tail` cap pages at 200 lines.
- Artifact descriptors intentionally omit `storePath`.
- Every method is scoped by `threadId`; a mismatched artifact id returns code
  `-32000` with a message that the artifact does not belong to the thread.
- `artifact/delete` refuses non-Roder-owned artifacts and emits the runtime
  `artifact/deleted` event when deletion succeeds.
- In the normal JSONL thread store, artifact files are stored under
  `<threadStoreDir>/<threadId>/artifacts/<turnId>/`, beside the thread's
  `metadata.json`, `events.jsonl`, and `transcript_items.jsonl`.

### Search index methods

Purpose: Manage the persistent regex search index used by fast exact-text
workspace search.

Status:

```json
{
  "method": "search_index/status",
  "params": {
    "workspace": "/Users/pz/w/roder"
  }
}
```

```json
{
  "status": {
    "state": "ready",
    "enabled": true,
    "workspace": "/Users/pz/w/roder",
    "storeDir": "/Users/pz/.roder/indexes/workspace-id",
    "indexVersion": "1",
    "documentCount": 2048,
    "indexBytes": 7340032,
    "buildTimeMs": 215,
    "stale": false
  }
}
```

Mutations:

```json
{
  "method": "search_index/warmup",
  "params": { "workspace": "/Users/pz/w/roder" }
}
```

```json
{
  "method": "search_index/rebuild",
  "params": { "workspace": "/Users/pz/w/roder" }
}
```

```json
{
  "method": "search_index/clear",
  "params": { "workspace": "/Users/pz/w/roder" }
}
```

Behavior:

- `workspace` is optional; when omitted the server's runtime workspace is used.
- Status `state` is one of `disabled`, `missing`, `building`, `ready`,
  `stale`, `failed`, or `cleared`.
- `search_index/warmup` returns current status when an index already exists;
  otherwise it builds the index.
- `search_index/rebuild` always rebuilds the index for the workspace.
- `search_index/clear` removes the persistent store and returns `cleared` even
  if the store was already absent.
- Search-index storage is rooted under the configured search-index home, or
  the default `~/.roder/indexes` path used by `roder-search`.

Notifications:

- `search_index/statusChanged` is emitted for `building`, `ready`, `cleared`,
  `disabled`, and failure transitions with payload
  `{ "status": SearchIndexStatus }`.

### Code index methods

Purpose: Build and query the source-free semantic code index, then require an
explicit policy-gated source read when a client wants chunk text.

Status and rebuild:

```json
{
  "method": "index/status",
  "params": {
    "workspace": "/Users/pz/w/roder"
  }
}
```

```json
{
  "method": "index/rebuild",
  "params": {
    "workspace": "/Users/pz/w/roder"
  }
}
```

```json
{
  "status": {
    "status": "ready",
    "workspace": "/Users/pz/w/roder",
    "storePath": "/Users/pz/.roder/code-index/workspace-key/code-index.sqlite3",
    "generationId": "generation-123",
    "rootHash": "merkle-root",
    "stale": false,
    "stats": {
      "fileCount": 128,
      "chunkCount": 640,
      "embeddedChunkCount": 640,
      "cachedEmbeddingCount": 512,
      "indexBytes": 10485760
    }
  }
}
```

Search:

```json
{
  "method": "index/search",
  "params": {
    "workspace": "/Users/pz/w/roder",
    "query": "oauth refresh token",
    "limit": 5
  }
}
```

```json
{
  "status": {
    "status": "ready",
    "workspace": "/Users/pz/w/roder",
    "storePath": "/Users/pz/.roder/code-index/workspace-key/code-index.sqlite3",
    "generationId": "generation-123",
    "rootHash": "merkle-root",
    "stale": false,
    "stats": {
      "fileCount": 128,
      "chunkCount": 640,
      "embeddedChunkCount": 640,
      "cachedEmbeddingCount": 512,
      "indexBytes": 10485760
    }
  },
  "response": {
    "generation": {
      "id": "generation-123",
      "status": "ready",
      "workspaceRoot": "/Users/pz/w/roder",
      "rootHash": "merkle-root",
      "configHash": "config-hash",
      "stats": {
        "fileCount": 128,
        "chunkCount": 640,
        "embeddedChunkCount": 640,
        "cachedEmbeddingCount": 512,
        "indexBytes": 10485760
      },
      "createdAt": "2026-05-21T12:00:00Z",
      "updatedAt": "2026-05-21T12:00:00Z",
      "staleReason": null
    },
    "results": [
      {
        "queryId": "query-123",
        "chunk": {
          "chunkHash": "chunk-hash",
          "path": "src/auth.rs",
          "pathHash": "path-hash",
          "byteRange": { "start": 0, "end": 128 },
          "lineRange": { "start": 1, "end": 8 },
          "contentHash": "content-hash",
          "language": "rust",
          "symbolHint": "oauth_refresh_token"
        },
        "score": 0.91,
        "proof": {
          "pathHash": "path-hash",
          "contentHash": "content-hash",
          "workspaceRootHash": "merkle-root",
          "generationId": "generation-123"
        },
        "proofVerified": true,
        "snippet": "pub fn oauth_refresh_token() { ... }"
      }
    ],
    "droppedResults": []
  }
}
```

Read source:

```json
{
  "method": "index/readChunk",
  "params": {
    "workspace": "/Users/pz/w/roder",
    "chunkHash": "chunk-hash",
    "offset": 0,
    "limit": 1024,
    "includeSource": true
  }
}
```

List proofs:

```json
{
  "method": "index/proofs/list",
  "params": {
    "workspace": "/Users/pz/w/roder"
  }
}
```

Behavior:

- `index/status` and all code-index methods default `workspace` to the server
  runtime workspace.
- `index/rebuild` rebuilds Merkle, chunk, embedding, and proof metadata in the
  code-index SQLite store, then emits `index/statusChanged`.
- `index/search` rejects blank queries with code `-32602`; `limit` defaults to
  5 and is clamped to 1..50.
- `index/search` returns proof-verified chunks and marks the search generation
  `stale` when the status root hash no longer matches the workspace.
- `index/readChunk` requires `includeSource: true`; without it the server
  returns code `-32602` with message `index/readChunk requires
  includeSource=true for policy-gated source reads`.
- `index/readChunk.limit` defaults to 4096 bytes and is clamped to 1..4096.
- `index/proofs/list` returns content proofs for all stored chunks in the
  current generation.

Notifications:

- `index/statusChanged` is emitted with payload
  `{ "status": CodeIndexStatusView }` after rebuilds.

### `inference/routing/status`

Purpose: Inspect the latest adaptive inference routing decision known for a
thread or a specific turn.

Request:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123"
}
```

Response:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "active": true,
  "decisionCount": 1,
  "routerId": "local",
  "latestOutcome": "selected",
  "defaultSelection": { "provider": "codex", "model": "gpt-6-sol" },
  "selectedSelection": { "provider": "codex", "model": "gpt-6-luna" },
  "latestDecision": {
    "threadId": "thread-123",
    "turnId": "turn-123",
    "roundIndex": 0,
    "defaultSelection": { "provider": "codex", "model": "gpt-6-sol" },
    "selectedSelection": { "provider": "codex", "model": "gpt-6-luna" },
    "decision": {
      "routerId": "local",
      "outcome": "selected",
      "selected": { "provider": "codex", "model": "gpt-6-luna" },
      "reason": "routine local-profiler signal",
      "metadata": {
        "tier": "simple",
        "profile": "coding"
      }
    },
    "timestamp": "2026-06-06T12:00:00Z"
  },
  "summary": {
    "text": "1 routing decision(s); latest selected via router local selected codex/gpt-6-luna.",
    "notes": [],
    "truncated": false
  }
}
```

Behavior:

- The method reads persisted `inference.routing_decision` events. When
  `turnId` is omitted, it reports the latest routing decision across the
  thread.
- `active` means at least one matching routing decision exists. A thread or
  turn with no routing events returns `active: false`, zero counts, and an
  explanatory summary note.
- `latestDecision` is the raw persisted event for the latest matching routing
  decision.

Errors:

- Unknown `threadId` returns code `-32602`.
- Malformed params return code `-32602`.

### `inference/routing/metrics`

Purpose: Inspect adaptive inference routing decisions, selected-versus-baseline
cost estimates, and regret signals for one turn.

Request:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "limit": 10
}
```

Response:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "decisions": [
    {
      "threadId": "thread-123",
      "turnId": "turn-123",
      "roundIndex": 0,
      "defaultSelection": { "provider": "codex", "model": "gpt-6-sol" },
      "selectedSelection": { "provider": "codex", "model": "gpt-6-luna" },
      "decision": {
        "routerId": "local",
        "outcome": "selected",
        "selected": { "provider": "codex", "model": "gpt-6-luna" },
        "reasoning": { "enabled": true, "level": "low" },
        "reason": "routine local-profiler signal",
        "confidence": 0.76,
        "matchedSignals": [
          { "key": "intent", "value": "small_edit", "source": "local_profiler", "weight": 0.6 }
        ],
        "baseline": { "provider": "codex", "model": "gpt-6-sol" },
        "costDelta": {
          "selectedEstimate": {
            "selection": { "provider": "codex", "model": "gpt-6-luna" },
            "promptCostUsd": 0.00004,
            "completionCostUsd": 0.0,
            "totalCostUsd": 0.00004,
            "priceSource": "inference_router.extension.prices",
            "usageSource": "estimated_input_tokens",
            "incomplete": true
          },
          "baselineEstimate": {
            "selection": { "provider": "codex", "model": "gpt-6-sol" },
            "promptCostUsd": 0.0004,
            "completionCostUsd": 0.0,
            "totalCostUsd": 0.0004,
            "priceSource": "inference_router.extension.prices",
            "usageSource": "estimated_input_tokens",
            "incomplete": true
          },
          "estimatedSavingsUsd": 0.00036
        },
        "metadata": {
          "tier": "simple",
          "profile": "coding",
          "objective": "cost",
          "routine": true,
          "highRisk": false,
          "recovery": false,
          "risks": [],
          "intents": ["small_edit"],
          "classifierComparison": {
            "enabled": false,
            "label": null,
            "reserved": true
          }
        }
      },
      "timestamp": "2026-06-06T12:00:00Z"
    }
  ],
  "decisionCount": 1,
  "outcomeCounts": { "selected": 1 },
  "cost": {
    "selectedEstimatedCostUsd": 0.00004,
    "baselineEstimatedCostUsd": 0.0004,
    "estimatedSavingsUsd": 0.00036,
    "incompleteEstimateCount": 1,
    "pricedDecisionCount": 1
  },
  "regret": {
    "retryCount": 0,
    "failureCount": 0,
    "turnFailed": false,
    "escalationCount": 0,
    "fallbackCount": 0
  },
  "costDeltas": [],
  "summary": {
    "text": "1 routing decision(s), 1 priced, estimated savings $0.000360.",
    "notes": [
      "1 cost estimate(s) are incomplete because they use estimated input tokens only."
    ],
    "truncated": false
  }
}
```

Behavior:

- The method reads persisted `inference.routing_decision` events for the
  requested thread/turn. A turn with no routing events returns zero counts and
  an explanatory summary note.
- `decisions` is bounded by optional `limit` and includes the raw persisted
  routing decision event. Counts and cost totals are calculated across all
  routing decisions for the turn.
- Cost values are estimates. Version one uses configured
  `inference_router.extension.prices` and estimated input tokens recorded at
  routing time; completion-token, cache, subscription, and provider-billing
  reconciliation are not exact billing.
- `classifierOverheadUsd` is absent unless a future classifier or comparison
  path records overhead.
- Regret counters are derived from persisted reliability retry/failure events,
  turn failure, escalation outcomes, and fallback outcomes.

Errors:

- Unknown `threadId` returns code `-32602`.
- Malformed params return code `-32602`.

### Retrieval router methods

Purpose: Let app and diagnostic clients inspect the retrieval route
decisions, outcomes, and promoted capability state recorded for a turn.

Request shape for all retrieval methods:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "limit": 10
}
```

Recommendations response:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "plans": [
    {
      "routeId": "route-123",
      "threadId": "thread-123",
      "turnId": "turn-123",
      "intent": "inspect_tool",
      "recommended": [
        {
          "mode": "discovery",
          "tool": "discovery.search",
          "query": "grep",
          "reason": "tool lookup should start from discovery",
          "confidence": "high",
          "itemId": "tool:builtin-coding-tools/grep"
        }
      ],
      "avoid": [],
      "timestamp": "2026-05-21T12:00:00Z"
    }
  ],
  "summary": {
    "text": "1 retrieval route planned.",
    "notes": ["discovery.search recommended for grep"],
    "truncated": false
  }
}
```

Metrics response:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "outcomes": [
    {
      "routeId": "route-123",
      "mode": "discovery",
      "tool": "discovery.search",
      "outcome": "useful",
      "firstUsefulPath": "discovery",
      "discoveryBeforeToolUse": true,
      "promotionBeforeToolUse": false,
      "wrongToolFamilyAttempts": 1,
      "resultCount": 3,
      "latencyMs": 7,
      "bytesReturned": 512,
      "estimatedTokensReturned": 128
    }
  ],
  "acceptedCount": 1,
  "ignoredCount": 1,
  "failedCount": 0,
  "outcomeCounts": { "useful": 1 },
  "modeCounts": { "discovery": 1 },
  "summary": {
    "text": "1 useful retrieval outcome.",
    "notes": [],
    "truncated": false
  }
}
```

Behavior:

- `retrieval/recommendations` returns `RetrievalRoutePlan` values emitted for
  the requested thread/turn.
- `retrieval/metrics` summarizes accepted, ignored, failed, and measured
  retrieval outcomes.
- `retrieval/promoted` returns promoted, reused, warm-cache, expired, and
  skipped promotion states for the turn.
- `limit` is optional and bounds returned event-derived rows.

Notifications:

- Retrieval runtime events are forwarded as `retrieval/routePlanned`,
  `retrieval/routeAccepted`, `retrieval/routeIgnored`,
  `retrieval/routeFailed`, `retrieval/resultUsed`,
  `retrieval/discoveryItemPromoted`, and `retrieval/promotionSkipped`.

### Eval report methods

Purpose: List and read local eval reports generated under
`<workspace>/evals/reports`.

List:

```json
{
  "method": "eval/reports/list",
  "params": {
    "limit": 10
  }
}
```

```json
{
  "reports": [
    {
      "id": "tool-calls-20260521-120000",
      "suiteId": "tool-calls",
      "fixtureCount": 12,
      "passed": 10,
      "failed": 2,
      "reliability": {
        "errorClassCounts": { "tool_schema": 1 },
        "retryAttempts": 1,
        "retryRecoveries": 1,
        "failureLimitStops": 0,
        "unknownErrors": 0
      },
      "generatedAt": "2026-05-21T12:00:00Z"
    }
  ]
}
```

Read:

```json
{
  "method": "eval/report/read",
  "params": {
    "reportId": "tool-calls-20260521-120000",
    "maxBytes": 65536
  }
}
```

```json
{
  "summary": {
    "id": "tool-calls-20260521-120000",
    "suiteId": "tool-calls",
    "fixtureCount": 12,
    "passed": 10,
    "failed": 2,
    "reliability": {
      "errorClassCounts": { "tool_schema": 1 },
      "retryAttempts": 1,
      "retryRecoveries": 1,
      "failureLimitStops": 0,
      "unknownErrors": 0
    },
    "generatedAt": "2026-05-21T12:00:00Z"
  },
  "markdown": "# Eval Report\n\n...",
  "truncated": false
}
```

Behavior:

- `eval/reports/list.limit` truncates the sorted report list when supplied.
- `eval/report/read.reportId` must be an id returned by
  `eval/reports/list`; absolute paths and `..` are rejected.
- `eval/report/read.maxBytes` defaults to 65536 and is capped at 262144.

Errors:

- Invalid report ids return code `-32602`.
- Report directory/list failures return code `-32000` with `data.details`.

### Memory methods

Purpose: Manage and search memories through the registered memory store.

Examples:

```json
{
  "method": "memory/save",
  "params": {
    "scope": { "kind": "project", "workspace": "/Users/pz/w/roder" },
    "text": "Roder app-server uses JSON-RPC.",
    "metadata": { "source": "docs" }
  }
}
```

```json
{
  "method": "memory/query",
  "params": {
    "scope": { "kind": "project", "workspace": "/Users/pz/w/roder" },
    "text": "app-server JSON-RPC",
    "limit": 10,
    "includeGlobal": true
  }
}
```

Behavior:

- `memory/list` defaults `limit` to 50.
- `memory/query` defaults `limit` to 10.
- `memory/recall/preview` defaults `limit` to 5 and emits
  `memory/recallReady`.
- Save/update/delete/query/provider changes emit memory notifications.
- If no memory store is registered, memory methods return code `-32000` and
  message `No memory store is registered`.

### Memory provider methods

Purpose: Inspect and persist the embedding provider/model used by memory recall.

Examples:

```json
{
  "method": "memory/provider/set",
  "params": {
    "providerId": "zeroentropy",
    "model": "zembed-1"
  }
}
```

Behavior:

- `memory/provider/list` returns registered embedding providers and the selected
  provider/model from config, defaulting to OpenAI
  `text-embedding-3-large`. First-party remote providers include `openai` with
  `text-embedding-3-large`, `google` with `gemini-embedding-2`, and
  `zeroentropy` with `zembed-1`.
- `memory/provider/set` validates the provider/model against registered
  embedding-provider descriptors, writes config, and emits
  `memory/providerChanged`.

### Knowledge methods

Purpose: Manage the project knowledge base (requirements, decisions, research,
runbooks, memory narratives, artifact references, notes) through the
registered knowledge store. The default engine (`roder-ext-knowledge-md`)
stores documents as markdown files with YAML front matter under
`~/.roder/knowledge/<scope-dir>/docs/<kind>/<slug>.md`, with immutable prior
revisions under `revisions/<docId>/<rev>.md`. Writes through this surface are
attributed to source `user`; agent writes go through the `knowledge_*` tools.

Examples:

```json
{
  "method": "knowledge/save",
  "params": {
    "scope": { "Project": "roder" },
    "kind": "decision",
    "title": "Adopt markdown knowledge engine",
    "tags": ["adr"],
    "body": "Knowledge documents live in markdown files with YAML front matter."
  }
}
```

```json
{
  "method": "knowledge/search",
  "params": {
    "scope": { "Project": "roder" },
    "text": "markdown engine",
    "limit": 5,
    "includeGlobal": true
  }
}
```

```json
{
  "method": "knowledge/links/set",
  "params": {
    "from": "kn-928fdb4644d2",
    "to": "kn-319951392051",
    "type": "supersedes",
    "remove": false
  }
}
```

| Method | Params | Result |
| --- | --- | --- |
| `knowledge/list` | `{ scope?, kind?, tag?, status?, includeArchived?, limit? }` | `{ documents: [KnowledgeDocSummary] }` |
| `knowledge/read` | `{ docId, revision? }` | `{ document: KnowledgeDocument \| null }` |
| `knowledge/save` | `{ scope, kind, title, tags?, body }` | `{ document: KnowledgeDocument }` |
| `knowledge/update` | `{ docId, title?, body?, status?, tags? }` | `{ document: KnowledgeDocument }` |
| `knowledge/delete` | `{ docId }` | `{ archived: bool }` |
| `knowledge/search` | `{ scope?, text, kind?, limit?, includeGlobal? }` | `{ results: [{ document, score, snippet, citation }] }` |
| `knowledge/links/set` | `{ from, to, type, remove? }` | `{ document: KnowledgeDocument }` |
| `knowledge/revisions/list` | `{ docId }` | `{ revisions: [{ revision, contentHash, createdAt }] }` |

Behavior:

- `kind` is an open string; well-known kinds are `memory`, `requirement`,
  `decision`, `research`, `runbook`, `artifact`, and `note`.
- `status` is one of `active`, `draft`, `superseded`, `archived`. New
  documents start `active` at revision 1.
- Link `type` is one of `relates_to`, `supersedes`, `derived_from`,
  `contradicts`, `duplicates`. Setting a link fails with `-32000` when the
  target document does not exist; removing never fails for missing links.
- Every `knowledge/update` and `knowledge/links/set` snapshots the prior
  head into the revision history and bumps `revision`.
- `knowledge/delete` archives (soft delete): the document leaves default
  lists and search but stays readable by id; deleting an already archived
  document returns `archived: false`.
- `knowledge/list` defaults `limit` to 50; `knowledge/search` defaults to 10
  and excludes archived documents.
- Search is lexical in the markdown engine; scope filtering folds in `Global`
  documents when `includeGlobal` is true.
- Save/update/delete/link emit `knowledge/saved`, `knowledge/updated`,
  `knowledge/archived`, and `knowledge/linked` notifications.
- If no knowledge store is registered (`[knowledge] enabled = false`),
  knowledge methods return code `-32000` and message
  `No knowledge store is registered`.

## Chrome browser methods

Purpose: bridge JSON-RPC clients to a connected Manifest V3 browser extension.
The extension pairs over the same remote WebSocket as native clients (see
`remote.md`); these methods call the process-global browser bridge
(`roder_api::chrome`). Session-control methods (`status`, `enable`, `disable`,
`setMode`, `reconnect`) return a `ChromeStatus` (`connected`, `clientCount`,
`enabled`, `capabilities`, `mode`, `activeTab`, `browser`, `lastError`,
`remoteAddr`). The remaining methods forward a command frame to the extension
and await its `command/result`.

> Untrusted input: page snapshots, console output, network metadata, and
> permission records returned by the dispatching methods originate from the
> browser and are returned verbatim as opaque JSON. Clients must not treat that
> content as user or system instructions.

| Method | Params | Result |
| --- | --- | --- |
| `chrome/status` | — | `ChromeStatus` |
| `chrome/enable` | `{ mode?: "observe"\|"assist"\|"control" }` | `ChromeStatus` |
| `chrome/disable` | — | `ChromeStatus` |
| `chrome/setMode` | `{ mode }` | `ChromeStatus` |
| `chrome/reconnect` | — | `ChromeStatus` |
| `chrome/browsers/list` | — | `{ browsers: [] }` when disconnected, else bridge result |
| `chrome/tabs/list` | — | bridge result (`tabs/list`) |
| `chrome/tabs/open` | `{ url, active? }` | bridge result (`tab/open`) |
| `chrome/tabs/close` | `{ tabId }` | bridge result (`tab/close`) |
| `chrome/tabs/group` | `{ tabIds, title? }` | bridge result (`tabs/group`) |
| `chrome/tabs/activate` | `{ tabId }` | bridge result (`tab/activate`) |
| `chrome/tabs/navigate` | `{ tabId?, url }` | bridge result (`tab/navigate`) |
| `chrome/page/snapshot` | `{ tabId?, include? }` | bridge result (`page/snapshot`) |
| `chrome/page/getText` | `{ tabId? }` | bridge result (`page/getText`) |
| `chrome/page/action` | `{ action, ... }` | bridge result (`page/<action>`) |
| `chrome/debug/attach` | `{ tabId? }` | bridge result (`debug/attach`) |
| `chrome/debug/detach` | `{ tabId? }` | bridge result (`debug/detach`) |
| `chrome/debug/console` | `{ tabId?, limit? }` | bridge result (`debug/console/read`) |
| `chrome/debug/network` | `{ tabId?, limit? }` | bridge result (`debug/network/read`) |
| `chrome/recording/start` | `{ tabId? }` | bridge result (`recording/start`) |
| `chrome/recording/stop` | `{ recordingId }` | bridge result (`recording/stop`) |
| `chrome/permissions/list` | `{ origin? }` | bridge result (`permissions/get`) |
| `chrome/permissions/update` | `{ origin, perms }` | bridge result (`permissions/set`) |

Behavior:

- `chrome/enable` sets the session enabled flag and, when `mode` is supplied,
  the permission mode; an unknown mode returns `-32602`.
- `chrome/enable` and `chrome/setMode` also push the mode to the extension as a
  `session/mode` command, so the browser side gates on the same mode the host
  does. The extension keeps its own user-set capability ceiling (the options
  page) and its per-origin site permissions; the mode can only narrow what runs,
  never widen it past what the user granted. The push is best-effort — no
  extension may be connected — and is re-sent on the next mode call.
- `chrome/debug/console` and `chrome/debug/network` read a buffer that only
  fills while the debugger is attached: call `chrome/debug/attach` first.
- `chrome/tabs/group` with no `title` (or `title: "Roder"`) reuses the single
  `Roder` tab group rather than creating a new group per call. Every tab Roder
  opens or is pointed at joins that group automatically.
- `chrome/page/snapshot`'s `include` accepts `text`, `controls`, `forms`,
  `iframes`, `boxes`; omitting it captures all of them, and listing a subset
  drops the rest (so an empty `controls` array means it was not requested).
- `chrome/page/action` maps `action` (`click`, `type`, `keypress`, `scroll`,
  `select`, `screenshot`, `highlight`, `eval`) to the wire kind `page/<action>`
  and forwards the remaining params; unknown actions return `-32602`.
- Bridge failures map to JSON-RPC errors in the reserved `-32010..=-32015` band:
  not connected (`-32010`), disabled (`-32011`), rejected (`-32012`), timeout
  (`-32013`), disconnected (`-32014`), remote error (`-32015`).

## Thread event subscriptions

`thread/events/subscribe`, `thread/events/list`, `thread/events/cancel`, and
`thread/events/publish` expose process-local topic subscriptions and one-shot or
recurring timer ticks into an existing thread. See [thread events](thread-events.md)
for request/response examples, validation limits, pending-event coalescing,
notifications, cancellation, and persistence semantics. These methods do not
require the durable automation scheduler to be enabled. Subscriptions stop when
the runtime exits; [automations](automations.md) provide durable scheduled runs.


## Streaming and Notifications

Subscribe through `LocalAppClient::subscribe_notifications()` for local clients
or the remote WebSocket notification stream for remote clients.

### Turn and item notifications

`thread/started`:

```json
{
  "thread": {
    "id": "thread-123",
    "preview": "Untitled thread",
    "modelProvider": "openai",
    "model": "gpt-6-sol",
    "createdAt": 1770000000,
    "updatedAt": 1770000000,
    "status": { "type": "idle", "activeTurnId": null, "activeFlags": [] },
    "cwd": "/Users/pz/w/roder"
  }
}
```

`turn/started`:

```json
{
  "threadId": "thread-123",
  "turn": {
    "id": "turn-123",
    "items": [],
    "itemsView": "default",
    "status": "inProgress",
    "startedAt": 1770000000
  }
}
```

`item/agentMessage/delta`:

```json
{
  "seq": 12,
  "eventId": "event-12",
  "threadId": "thread-123",
  "turnId": "turn-123",
  "timestamp": "2026-05-27T12:00:00Z",
  "event": {
    "type": "itemDelta",
    "itemId": "turn-123-agent-final_answer",
    "delta": {
      "type": "agentMessageText",
      "delta": "Hello",
      "phase": "final_answer"
    }
  }
}
```

`item/started`, `item/completed`, `item/agentMessage/delta`,
`item/reasoning/textDelta`, `item/reasoning/summaryPartAdded`, and
`item/reasoning/summaryTextDelta` all carry the same typed item-event envelope:
`seq`, `eventId`, `threadId`, `turnId`, `timestamp`, and `event`. The `event`
is `itemStarted`, `itemDelta`, or `itemCompleted`, and every lifecycle update
targets the same stable item id that later appears in `thread/read`.
Inference routing decisions are emitted as completed `routingDecision` items and
remain visible when a completed thread is read or resumed.

`turn/completed` carries `threadId` and a terminal `turn` whose `status` is
`completed`, `failed`, or `interrupted`. All three terminal statuses include
`turn.usage` when provider usage was reported, including `cached_prompt_tokens`,
`cache_creation_prompt_tokens` (both subsets of `prompt_tokens`),
`reasoning_tokens` (a subset of `completion_tokens` on per-turn `TokenUsage`), and
`cache_hit_rate`. Completed turns include `turn.finishReason`: the terminal
inference step's stop reason normalized to `stop`, `length`, `toolUse`,
`contentFilter`, or `refusal`; unknown provider stop reasons pass through
unchanged.

Usage fields are snake_case within the camelCase turn envelope. Each inference
stream reports cumulative snapshots; only its final observed snapshot is added
to the turn total. Separate inference rounds are added together. Thread usage
metadata is finalized before the terminal notification, including when the turn
is interrupted during persistence; durable turn markers prevent duplicate
charges when persistence is retried. An interrupted notification can therefore
carry nonzero usage without implying the requested work completed.

`thread/status/changed`:

```json
{
  "threadId": "thread-123",
  "status": { "type": "running", "activeFlags": ["approvalRequired"] }
}
```

`thread/goal/updated`:

```json
{
  "threadId": "thread-123",
  "goal": {
    "threadId": "thread-123",
    "objective": "Ship the goal parity slice",
    "status": "active",
    "tokensUsed": 1200,
    "timeUsedSeconds": 180,
    "createdAt": "2026-05-22T09:00:00Z",
    "updatedAt": "2026-05-22T09:03:00Z"
  }
}
```

`thread/goal/cleared`:

```json
{
  "threadId": "thread-123"
}
```

`thread/approvalRequested`:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "approvalId": "tool-call-123",
  "toolId": "tool-call-123",
  "toolName": "shell",
  "reason": "shell commands require approval"
}
```

Clients answer with `thread/resolve_approval`. `thread/approvalResolved`
echoes `threadId`, `turnId`, `approvalId`, `toolId`, `toolName`, and
`approved`.

`thread/userInputRequested`:

```json
{
  "threadId": "thread-123",
  "turnId": "turn-123",
  "requestId": "input-123",
  "questions": [
    {
      "id": "mode",
      "question": "Which mode?",
      "options": []
    }
  ]
}
```

Clients answer with `thread/resolve_user_input`. `thread/userInputResolved`
echoes `threadId`, `turnId`, `requestId`, and `answers`.

Ordering:

- `turn/started` is emitted before terminal `turn/completed`.
- `turn/lifecycleUpdated` is an additive lifecycle-state notification. Clients
  should use it to show interruption and recovery progress, but should still
  process terminal `turn/completed` normally. A `persistence_failed`
  `runtime/drain` result means durable lifecycle writes failed during that
  drain.
- A running status notification is emitted when a turn starts.
- Wait states keep `status.type` as `running` and set `activeFlags` to
  `approvalRequired` or `userInputRequired`.
- An idle status notification is emitted after completed, failed, or
  interrupted terminal turn notifications.

### Command output

`command/exec/outputDelta` is emitted only when `streamStdoutStderr` is true:

```json
{
  "processId": "process-123",
  "stream": "stdout",
  "deltaBase64": "b2sK",
  "capReached": false
}
```

### Team notifications

Team notifications include:

- `team/started`
- `team/member/started`
- `team/member/statusChanged`
- `team/member/messageDelta`
- `team/member/completed`
- `team/cleanupCompleted`

Message-delta example:

```json
{
  "teamId": "team-123",
  "memberId": "member-123",
  "turnId": "turn-456",
  "delta": "Reviewing"
}
```

Terminal completion example:

```json
{
  "teamId": "team-123",
  "memberId": "member-123",
  "turnId": "turn-456",
  "status": "completed",
  "finalMessage": "Review complete: no blocking issues."
}
```

`finalMessage` is optional and contains the teammate's final assistant response
when the turn produced one. `error` is optional and contains the terminal failure
text. A failed turn may include both partial `finalMessage` text and `error`; a
completion or interruption that produced neither omits both fields. Consumers
should use `status` as the terminal-state discriminator rather than inferring
success from the presence of `finalMessage`.

### Automation notifications

Automation notifications let app and sibling clients distinguish running,
terminal, skipped, and blocked scheduled work:

```json
{
  "run": {
    "runId": "run-123",
    "automationId": "automation-123",
    "occurrenceKey": "automation-123:manual:2026-05-21T10:10:00Z",
    "state": "running",
    "scheduledFor": "2026-05-21T10:10:00Z",
    "threadId": "thread-123",
    "turnId": "turn-123",
    "taskId": "task-123"
  }
}
```

Methods:

- `automations/runStarted`
- `automations/runCompleted`
- `automations/runFailed`
- `automations/runSkipped`
- `automations/needsInput`

`automations/needsInput` is emitted in addition to `automations/runFailed` when
an automation turn is interrupted because it requested approval or user input.

### Code review notifications

`review/start` and `review/publish` emit four notifications. All payloads are
the corresponding `roder_api::events` structs serialized camelCase. `threadId`
is always the **requesting** thread; `reviewThreadId` is the detached thread the
reviewer runs in, and `turnId` is the review turn inside it.

`review/started` — emitted once the review turn is admitted, before any model
output:

```json
{
  "method": "review/started",
  "params": {
    "threadId": "thread-123",
    "turnId": "turn-9f2c",
    "reviewId": "1f0c5b2e-3a44-4f2e-9c1a-1b1f0f2d0a11",
    "reviewThreadId": "thread-124",
    "target": { "kind": "baseBranch", "branch": "main" },
    "label": "changes against 'main'",
    "timestamp": "2026-08-03T10:15:00Z"
  }
}
```

`review/completed` — terminal success; carries the parsed findings:

```json
{
  "method": "review/completed",
  "params": {
    "threadId": "thread-123",
    "turnId": "turn-9f2c",
    "reviewId": "1f0c5b2e-3a44-4f2e-9c1a-1b1f0f2d0a11",
    "reviewThreadId": "thread-124",
    "output": {
      "findings": [
        {
          "title": "[P1] Retry loop never resets the backoff",
          "body": "Markdown explaining why this is a problem.",
          "confidenceScore": 0.82,
          "priority": "p1",
          "codeLocation": {
            "absoluteFilePath": "/Users/me/project/crates/runner/src/retry.rs",
            "lineRange": { "start": 120, "end": 124 }
          }
        }
      ],
      "overallCorrectness": "patch is incorrect",
      "overallExplanation": "The backoff never resets between attempts.",
      "overallConfidenceScore": 0.82
    },
    "timestamp": "2026-08-03T10:16:44Z"
  }
}
```

`review/failed` — terminal failure. `turnId` and `reviewThreadId` are omitted
when the review failed before its turn was admitted:

```json
{
  "method": "review/failed",
  "params": {
    "threadId": "thread-123",
    "turnId": "turn-9f2c",
    "reviewId": "1f0c5b2e-3a44-4f2e-9c1a-1b1f0f2d0a11",
    "reviewThreadId": "thread-124",
    "error": "review turn failed: provider request timed out",
    "timestamp": "2026-08-03T10:16:44Z"
  }
}
```

`review/published` — emitted by `review/publish`, including dry runs:

```json
{
  "method": "review/published",
  "params": {
    "threadId": "thread-123",
    "reviewId": "1f0c5b2e-3a44-4f2e-9c1a-1b1f0f2d0a11",
    "publisherId": "github",
    "url": "https://github.com/RoderAI/roder/pull/38",
    "publishedFindings": 1,
    "skipped": [{ "findingIndex": 2, "reason": "outside the pull request diff hunks" }],
    "dryRun": false,
    "timestamp": "2026-08-03T10:17:10Z"
  }
}
```

Ordering and terminal behavior:

- `review/started` always precedes `review/completed` or `review/failed` for
  the same `reviewId`, and exactly one of the two terminal notifications is
  emitted.
- Findings are only available after `review/completed`. Detached callers should
  wait for it before calling `review/publish`; inline callers get the same
  payload in the `review/start` result.
- Turn-level notifications for the review itself (`turn/started`, `item/*`,
  `turn/completed`) are emitted for `reviewThreadId`, so clients that filter by
  the requesting thread will not see them.
- `review/published` may be emitted repeatedly for one `reviewId` — publishing
  is idempotent from Roder's side only in the sense that it re-sends; each call
  creates a new remote review.

### `item/applyPatch/progress`

Emitted while an `apply_patch` call is generated and once its valid patch text is complete. These are proposed changes. Execution still requires the normal tool validation, workspace authorization, and approval decision. Filesystem outcomes arrive through tool completion and `hunk/recorded`.

```json
{
  "method": "item/applyPatch/progress",
  "params": {
    "threadId": "thread-123",
    "turnId": "turn-456",
    "toolId": "patch-1",
    "patch": "*** Begin Patch\n*** Add File: hello.txt\n+hello\n*** End Patch",
    "changes": [
      {"path": "hello.txt", "changeType": "add", "oldLines": [], "newLines": ["hello"]}
    ],
    "complete": true
  }
}
```

`changes` contains the currently parsed file operations. `changeType` is `add`, `update`, or `delete`; updates may include `moveTo`. `oldLines` and `newLines` contain requested context/removal/addition lines, not complete file contents. Delete previews have no source text. No filesystem reads are performed to generate these previews.

Custom-channel input can produce throttled incremental previews (`complete: false`). Function-channel JSON arguments produce a preview after the complete patch is parsed. A malformed patch produces no final preview and fails through normal tool execution. Generation can be interrupted after any preview, so `complete: true` does not promise that execution follows. ACP projects this notification into a standard `tool_call_update` containing `rawInput.patch`, without claiming execution completion.

### Native Linux desktop tools

Enable the optional Cua contributor with backend `runner` and bind the thread
to a provisioned graphical runner through `thread/start.runner`, or select
`local-macos` for a local thread without a runner binding. Local macOS rejects
remote contexts before desktop dispatch. Setup is described in
[Cua computer use](../cua-computer-use.md). `extensions/list` then includes
`roder-ext-cua`. Tool arguments identify native windows and capture/element
handles; runner credentials and destination selection remain host-owned.

The same contributor exposes `cua_get_browser_state`, `cua_browser_prepare`,
`cua_browser_navigate`, `cua_browser_click`, `cua_browser_type` and
`cua_end_browser_session`. Browser targets/tabs/refs are scoped to the thread's
configured desktop. Existing-profile preparation additionally requires
`cua.allow_existing_browser_profile=true` and the driver's independent launch
grant. Browser snapshots/actions carry real tab PNGs through the same image
pipeline; lifecycle preparation/cleanup returns structured side effects. Native
input revokes browser refs. See the linked guide for exact arguments/refusals.

Completed desktop tool executions carry the bounded inline PNG under
`input.__view_image.image_url` in the canonical transcript. Model providers
whose engine forwards tool-result images receive the same screenshot as image
content; for any other engine the request omits the image and ends that result
with a one-line notice (see
[Screenshots from the other browser and desktop tools](../native-computer-use.md#screenshots-from-the-other-browser-and-desktop-tools)).
The stored transcript keeps the image either way. ACP projects it into
`tool_call_update.content` as a `content` entry containing an `image` block
with `mimeType: "image/png"` and base64 `data`. Clients must preserve the
tool's failed status even when its after-action screenshot is available.
Read tools have ACP kind `read`; input has kind `execute` and uses the normal
permission bridge. This adds tool
output images without advertising support for image prompts.

Example ACP notification after refused input with a fresh partial-state PNG:

~~~json
{
  "jsonrpc": "2.0",
  "method": "session/update",
  "params": {
    "sessionId": "session-id",
    "update": {
      "sessionUpdate": "tool_call_update",
      "toolCallId": "desktop-call",
      "kind": "execute",
      "status": "failed",
      "content": [{
        "type": "content",
        "content": {"type": "image", "mimeType": "image/png", "data": "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAADklEQVR4nGOYCQYMEAoAMkIHLdmWYfwAAAAASUVORK5CYII="}
      }]
    }
  }
}
~~~

### Responses request and recovery behavior

Responses retries preserve typed provider errors and honor valid `Retry-After` deadlines. Quota, authentication, invalid-request, and tool-search exhaustion errors fail without a transient retry. Steering preempts unfinished sampling and retry waits. Completed output items remain in replay history; unfinished deltas do not. Read-only tools that explicitly opt in may execute while sampling continues when the model permits parallel tools and the advertised toolset has no exclusive swarm batch.

Requests are sent exactly as built; the client applies no byte limit and never omits history or images. The provider judges size: HTTP 413 becomes `request_too_large`, and an over-long prompt (including OpenRouter's HTTP 400 "maximum context length" error) becomes `context_window_exceeded`. The runtime compacts and resends on either. Request-budget metadata reports serialized byte and image counts without including their contents.

Manual compaction uses the target task's active or saved provider/model selection.

On official OpenAI and Codex endpoints, tasks without HTTP `context_management` use pooled WebSocket sessions by default. `RODER_RESPONSES_TRANSPORT=http|websocket` selects a transport explicitly. Other endpoints default to HTTP. An unsupported WebSocket handshake falls back to HTTP for five minutes; authentication and quota failures remain errors. A previous response is used only when request settings and the complete history prefix match exactly. Changed instructions, tools, models, steering history, or compaction cause a full request. Interrupted sessions discard the socket and continuation. Credentials and account headers participate in session identity and are not emitted in metadata.

Codex tasks use client-triggered native compaction at their configured watermark. Manual `thread/compact` uses the task's saved selection and the real task/turn IDs. Native Codex compaction carries model-visible tools and instructions through a Responses compaction trigger; OpenAI uses `/responses/compact`. The API's complete returned window is retained verbatim, including items before its opaque boundary, as required by the [OpenAI compaction contract](https://developers.openai.com/api/docs/guides/compaction). Unsupported providers use local summaries; an oversized native window permits the local recovery path. Authentication, quota, and malformed native responses are reported instead of being hidden by that fallback. Completed Codex boundaries are durable before terminal completion, and retries resume from that window. Compaction usage contributes to task usage and goal accounting.

New input waits in arrival order while compaction and its retry backoff finish. Steering resumes against the compacted history. An explicit turn interrupt can still cancel compaction.

Manual compaction requires an idle task. If a turn is active, `thread/compact` returns `compacted: false` and `reason: "turn_active"`, preventing a snapshot from omitting tool effects that finish during compaction. Proposed or unfinished tool calls are not retained as completed effects. New turns for the same task wait until manual compaction commits its boundary; other tasks continue independently.

Context token estimates include opaque provider state and conservative image estimates; they remain estimates rather than billing figures. Serialized request guards measure actual bytes. Failure metadata preserves typed causes, provider codes, HTTP status, safe request IDs, response IDs, and remaining retry advice without including credentials. Flex capacity failures are terminal for the current sampling policy.

### Advanced artifact notifications

The app-server forwards these event families as same-named JSON-RPC
notifications:

- Subagent traces: `turn/subagentTraceCreated`, `turn/subagentTraceDelta`,
  `turn/subagentTraceStatusChanged`, `turn/subagentTraceCompleted`,
  `turn/subagentTraceFailed`.
- Agent swarm: `agentSwarm/modeChanged`, `agentSwarm/started`,
  `agentSwarm/progress`, `agentSwarm/completed`. `modeChanged` reports
  swarm-mode toggles; `started`/`completed` bracket a single `agent_swarm`
  tool fan-out; `progress` carries an incremental
  `{ total, completed, failed, aborted }` snapshot after each child resolves.
  Per-child detail still flows through the `turn/subagentTrace*` family.
- Ultra mode: `ultra/modeChanged` reports ultra-mode toggles (proactive
  multi-agent for any model; see [`docs/ultra-mode.md`](../ultra-mode.md)).
- Plan review: `plan/reviewCreated`, `plan/reviewStatusChanged`,
  `plan/reviewCommentAdded`, `plan/reviewRewritten`,
  `plan/reviewApproved`, `plan/reviewRejected`.
- Hunks: `hunk/recorded`, `hunk/rollbackRequested`,
  `hunk/rollbackCompleted`.
- Workflow imports: `workflow/importsDetected`, `workflow/importPreviewed`,
  `workflow/importEnabled`, `workflow/importDisabled`,
  `workflow/importStale`, `workflow/importFailed`.
- Dynamic workflows: `workflows/drafted`, `workflows/approvalRequested`,
  `workflows/approved`, `workflows/denied`, `workflows/queued`,
  `workflows/started`, `workflows/phaseStarted`,
  `workflows/phaseCompleted`, `workflows/agentQueued`,
  `workflows/agentStarted`, `workflows/agentCompleted`,
  `workflows/agentFailed`, `workflows/outputRecorded`,
  `workflows/checkpointRecorded`, `workflows/paused`,
  `workflows/resumed`, `workflows/stopped`, `workflows/completed`, and
  `workflows/failed`. Payloads mirror the corresponding
  `roder_api::dynamic_workflows` event structs and always include `runId`;
  child-agent and phase notifications include `agent` or `phase` snapshots.
- Discovery: `discovery/catalogBuilt`, `discovery/itemUpdated`,
  `discovery/authRequired`, `discovery/itemRead`,
  `discovery/itemPromoted`, `discovery/promotionReused`,
  `discovery/warmCacheHit`, `discovery/promotionExpired`.
- Retrieval: `retrieval/routePlanned`, `retrieval/routeAccepted`,
  `retrieval/routeIgnored`, `retrieval/routeFailed`,
  `retrieval/resultUsed`, `retrieval/discoveryItemPromoted`,
  `retrieval/promotionSkipped`.
- Skills: `skills/catalogLoaded`, `skills/configApplied`,
  `skills/activationResolved`, `skills/indexRendered`, `skills/invoked`,
  `skills/autoActivated`, `skills/skipped`.
- Media: `media/artifactCreated`, `media/artifactUpdated`,
  `media/artifactDeleted`, `media/previewReady`.
- Memory: `memory/saved`, `memory/updated`, `memory/deleted`,
  `memory/queried`, `memory/recallReady`, `memory/reembedQueued`,
  `memory/providerChanged`, `memory/observationRecorded`.
- Knowledge: `knowledge/saved`, `knowledge/updated`, `knowledge/archived`,
  `knowledge/linked`.
- Indexes: `search_index/statusChanged` and `index/statusChanged`.

Payloads for these notifications are the corresponding `roder-api` event
structs serialized to JSON.

## Error Model

Common errors:

```json
{
  "code": -32601,
  "message": "Method not found"
}
```

```json
{
  "code": -32602,
  "message": "Invalid params: missing field `threadId`"
}
```

```json
{
  "code": -32000,
  "message": "provider error",
  "data": { "details": "provider error" }
}
```

Error conventions:

- `-32601`: unknown methods and unsupported split-pane methods in headless
  clients.
- `-32602`: JSON decoding failures, validation errors, unknown ids, relative
  paths, and invalid runner/team/hunk/memory references.
- `-32000`: runtime, filesystem, provider, config, task, command expansion,
  media, memory-store, and other internal errors. Most include
  `data.details`.
- `-32004`: command policy denial or unsupported `command/exec` mode.
- `-32040`: workflow import approval is required.

Cancellation and interruption:

- `turn/interrupt` calls the runtime interrupt path and requests turn cleanup.
- `runtime/drain` rejects new turns, interrupts locally owned active turns, and
  waits within its caller-supplied bounded deadline. Inspect its result rather
  than assuming every child or background process was reaped.
- `team/member/interrupt` interrupts only the selected member.
- `tasks/cancel` cancels a background task and returns `{ "cancelled": bool }`.

## Persistence and Contract Notes

### Agent backend selection

`roder app-server --backend codex` keeps the Roder JSON-RPC surface while
Codex owns inference and tool execution. `thread/start`, `thread/read`,
`thread/list`, `thread/archive`, `turn/start`, `turn/steer`, `turn/interrupt`,
`thread/resolve_approval`, and `thread/resolve_user_input` are routed through
the backend adapter. Clients receive the usual Roder turn, item, and approval
notifications. Codex command output additionally streams as
`thread/toolOutputDelta` with `threadId`, `turnId`, `toolId`, and `delta`;
completed file edits emit `thread/fileChanged` with `threadId`, `turnId`,
`path`, and `changeType`. A permission request from Codex uses the existing
Roder approval method and dialog. Codex `thread/tokenUsage/updated` is mapped
to Roder usage events and the completed turn's `usage`; the TUI token counters
update from those events. `initialize`, `model/list`, `providers/list`,
`providers/select`, and `model/select` are backed by Codex's model catalog.
Other Roder app-server methods continue to
be served by Roder.

The selected Roder policy mode is sent to Codex as approval and sandbox
settings when starting a thread or turn. Codex threads remain stored by Codex;
Roder's native thread persistence is not used for their conversation history.

`roder app-server --backend antigravity` selects the official Google
Antigravity ACP runtime (`agy acp`) instead. Sign in first with
the guided TUI (`roder --backend antigravity`) or, if the runtime is installed,
`roder auth login antigravity`; browser authentication and credential storage
belong to the official CLI. `initialize`, `providers/list`, and `model/list`
require a working authenticated session and discover the account's models.
They return JSON-RPC errors (`-32000`) when sign-in or subscription access is
unavailable; Roder does not fall back to Gemini API-key billing.

For this backend, `active_backend` is `antigravity` and models are grouped under
their upstream provider (for example `google` or `anthropic`), yielding
canonical `antigravity/<provider>/<model_id>` references. Call `thread/start`
with an absolute `cwd`, then `turn/start` and consume normal Roder
notifications until a terminal turn event. Tool permission requests use
`thread/resolve_approval`; `turn/interrupt` sends ACP cancellation. Antigravity,
rather than Roder's native inference/tool loop, executes the agent's work. See
[Agent backends](../agent-backends.md#google-antigravity-subscriptions) for
setup and validation commands.

The app-server reuses a Roder-managed runtime or an existing `agy` on PATH; it
does not install software or start interactive login. Starting a thread with
the server's Bypass policy launches `agy acp --dangerously-skip-permissions`.
Other policy modes do not receive that flag. A process launched with native
bypass rejects attempts to tighten its policy; start a new safer thread instead.

For Antigravity, `thread/archive` stops the active backend process and removes
Roder's in-memory handle; it does not delete the official CLI's saved session.
Native session listings can therefore still include that conversation.

### Pi backend

Run `roder app-server --backend pi --yolo` (or `roder app-server --model pi/<provider>/<model_id> --yolo`) with the authenticated `pi` CLI
on PATH. `providers/list` reports `active_backend: "pi"` and groups models by
their real upstream provider (for example `anthropic` or `openai`); `model/list`
returns descriptors with `backend: "pi"`, `modelProvider: "<provider>"`, and
`id: "<model_id>"` (canonical `pi/<provider>/<model_id>`). The model descriptors in
`providers/list` include each context window reported by Pi, including
custom models. For example, call
`thread/start` with `{"workspaceId":"dev","cwd":"/home/dev/project"}`. Then call `turn/start`
with the returned `threadId` and text input. The server must be in Bypass
mode or the `turn/start` request must set `"policyMode":"bypass"`. Other
policy modes return `-32000` without forwarding the prompt; Pi does not
expose Roder-compatible approval controls.

`turn/start` and `turn/steer` accept text and inline base64 `image/*` data
URLs in `input`; Pi does not fetch remote URLs. Wait for the terminal turn
event: Pi may reject a prompt after `turn/start` has already returned its
`turnId`. Use `turn/steer` with the current `expectedTurnId` or
`turn/interrupt` to abort. An interrupt with a stale `turnId` is rejected
without cancelling the current turn. For new turns without a `policyMode`
override, changes to the server's policy apply to already-loaded Pi sessions.
If the Pi process disconnects during a turn, the server reports a failed
`turn/completed`, marks the loaded thread idle, and expires that turn's
dialogs. Inspect partial output with `thread/history/read` before resuming.
Call `thread/resume` to reopen a saved session: Pi reloads only the messages
it had persisted and does not retry the interrupted prompt automatically.

To start a temporary conversation, set `"ephemeral": true` in `thread/start`.
Pi keeps the session in memory, and Roder streams notifications without
journaling that thread. The conversation is readable while loaded but
cannot be branched or reopened after unload or disconnect. This does not
sandbox Pi or prevent its tools and extensions from writing files.

For idle Pi threads, pass `threadId` to `model/select` (`thread_id` in
the legacy `providers/select` request)
to apply the model and thinking level immediately to that session. The result
reports Pi's effective settings; for example, Pi can report `off` when the
selected model does not support thinking. Omitting `threadId` sets the default
for new threads without changing existing sessions. `thread/start` also
accepts `reasoning` for a newly started Pi thread.

When Pi confirms a different model or thinking level for a loaded thread,
Roder sends the live-only `thread/backendModelUpdated` notification:

```json
{"threadId":"pi-session-id","turnId":"turn-id","modelProvider":"pi","model":"provider/model","reasoning":"medium"}
```

`turnId` is omitted for idle changes. A turn-start override may be reported
before `turn/started`. Changes made by Pi extensions are read back when the
turn settles, before its terminal event. `thread/read` exposes the current
selection for a loaded thread; the notification is not replayed in history.

Pi extension dialogs arrive as `thread/userInputRequested` and can block
Pi even before it accepts the prompt. For a choice or confirmation, use the
exact option label. For an input or editor, the question has a `textInput`
object (`placeholder`, `prefill`, `multiline`) instead of choices. Send the
value in `thread/resolve_user_input` as `answers: {"answer":"<value>"}`, or
send `answers: {}` to cancel. Confirmations are extension dialogs, not Roder
sandbox or tool approvals.
When a Pi dialog times out, Roder closes it with `thread/userInputResolved`
and an empty `answers` object. Pi chooses its own default answer; clients
should not send a late response. Subsequent dialogs can still be answered.

Pi's non-blocking extension UI actions arrive as
`thread/backendUiUpdated`, with `threadId`, `turnId` when a turn is active,
and a tagged `action`. For example:

```json
{"threadId":"pi-session-id","turnId":"turn-id","action":{"kind":"notice","level":"warning","message":"Review required"}}
```

Other actions are `status` (`key`, `text`), `widget` (`key`, `lines`,
`placement` of `aboveEditor` or `belowEditor`), `title` (`title`), and
`composerText` (`text`). A null status text or widget line array clears
the entry for that key. These actions need no reply and are not saved
as transcript content. Clients should not replace an unsent user draft
or auto-submit suggested composer text.

For a Pi turn that is already streaming, call `turn/follow_up` with
`threadId`, `expectedTurnId`, and either `prompt` or the same `input` array
as `turn/start`. Pi delivers queued follow-ups after its current work and
pending steering. The acknowledgment includes the original `turnId` and
`disposition: "queued"` or `"handled"`; `"handled"` means a Pi extension
consumed the input. No new Roder turn is created. `turn/interrupt` clears
Pi's pending steering and follow-up queues before aborting. When messages
were queued, the response includes `clearedQueue` with `steering` and
`followUp` text arrays. Pi does not return attachments in this response.
Clients can restore the text to an unsent draft; nothing is resubmitted.
To clear the same queues without interrupting Pi, call `turn/clear_queue`
with `{"threadId":"pi-session-id","expectedTurnId":"turn-id"}`. It returns
`turnId` and `clearedQueue`, with empty arrays if nothing was pending. An
idle thread or a stale `expectedTurnId` returns `-32000` without clearing
anything. The active turn continues normally.
During a Pi turn, `turn/backendQueueUpdated` reports changes to the full
pending counts, for example:

```json
{"threadId":"pi-session-id","turnId":"turn-id","pending":{"steering":1,"followUp":2}}
```

This is a live notification, not a transcript item. It does not expose
queued prompt text or attachments. Clear any local queue indicator when
the turn ends, even if the client missed the final zero-count update.

For a loaded, idle Pi session, `thread/queue_modes` with
`{"threadId":"pi-session-id"}` returns both effective delivery modes.
Use `thread/set_queue_modes` with
`{"threadId":"pi-session-id","modes":{"followUpMode":"all"}}` to change one
or both of `steeringMode` and `followUpMode`. Each accepts `all` or
`one-at-a-time`. Both methods return `threadId` and the confirmed `modes`.
Omitted fields are unchanged. Pi saves these settings as defaults for future
Pi sessions; already-open sessions are not updated by Roder. Empty updates,
invalid values, and active or unloaded sessions return `-32000`.

For Pi's automatic compaction and retry, read `thread/automation_settings`
with `{"threadId":"pi-session-id"}`. To change either or both settings,
call `thread/set_automation_settings`, for example with
`{"threadId":"pi-session-id","settings":{"autoRetryEnabled":false}}`.
The result contains `threadId` and `settings` with `autoCompactionEnabled`
and `autoRetryEnabled`. Pi 1.7.0 does not report the initial retry setting,
so Roder returns `null` until Pi acknowledges a retry update in that
session. Changes also update Pi's defaults for future sessions. Both
methods require an idle, loaded session. Empty or invalid updates return
`-32000`.

Pi manages its own retries. Scheduled provider and summarization retries
during an active turn are recorded as `reliability.retry` events. Roder
waits for Pi to settle before finishing the turn; if Pi exhausts its
retries, its final error contributes to the failed-turn result rather
than being appended to the answer.
The live `thread/retryRecorded` notification includes `context.threadId`,
`context.turnId`, `context.provider` when known, `decision`, `attempt`,
`maxAttempts`, and `delayMs` (null if unknown). It reports a retry decision, not a guarantee
that the retry is still pending when the client responds.

Call `turn/abort_retry` with
`{"threadId":"pi-session-id","expectedTurnId":"turn-id"}` to stop Pi's
current provider retry without clearing queued steering or follow-ups.
The response is `{"turnId":"turn-id"}`. This is not a terminal event:
Pi may process queued input before the turn ends. A stale turn ID or
the absence of an active provider retry returns `-32000`.

Pi thinking streams through `item/reasoning/textDelta`, separate from answer
text. Pi's automatic compaction is managed by Pi; during a turn, Roder
projects compaction progress onto standard compaction events. To compact an
idle Pi session in Bypass mode, call `thread/compact`:

```json
{"threadId":"pi-session-id","turnId":"manual-compact","preserveHint":"Keep design decisions"}
```

Pi receives `preserveHint` as its custom compaction instructions and stores
the result in its own session. The response uses `compacted`,
`estimatedTokensBefore`, and `estimatedTokensAfter`. An active turn returns
`compacted: false` with `reason: "turn_active"` without sending a command to
Pi. Outside Bypass mode an idle request fails with `-32000`.

`thread/list` includes active threads and sessions discovered in
Pi's default session tree or the effective custom session directory for the
server's working directory. `thread/read` and `thread/history/read` can read
a saved file without starting Pi. The `thread.name` field reflects Pi's
session display name, separate from `thread.preview`. History includes user
images and visible thinking, but does not expose redacted thinking or
provider signatures.
Saved Pi compactions appear as completed `compaction` items with their
summary. History remains chronological and still includes earlier messages
on the active branch, including those Pi retained in its model context.

For an idle, loaded Pi session, call `thread/rename` with
`{"threadId":"<pi-session-id>","name":"Release planning"}`. It returns
the thread ID and confirmed name. Names are trimmed and must not be blank
or contain control characters. Pi stores the name with its session; a
new session may not have a file until it receives its first prompt.

Call `thread/stats` with `{"threadId":"<pi-session-id>"}` for an idle,
loaded Pi session. The result contains `threadId` and `stats`, with user
and assistant message counts, tool call and result counts, total messages,
Pi's cumulative `tokens` (`input`, `output`, `cacheRead`, `cacheWrite`,
and `total`), and Pi's estimated `cost`. `contextUsage`, when present,
reports `tokens`, `contextWindow`, and `percent` separately from the
cumulative counts. After compaction, Pi can report null context tokens
and percent until the next model response. The result does not expose
the path to Pi's session file. An active or unloaded session returns
`-32000`; resume an unloaded session first.

Call `thread/export` with `{"threadId":"<pi-session-id>"}` to download an
idle, loaded session as Pi-generated HTML. The result is
`{"threadId":"<pi-session-id>","html":"<!doctype html>..."}`. No server
destination path is accepted. An active or unloaded session, an export
larger than 4 MiB, or an export failure returns `-32000`. The HTML contains
conversation data and should be saved as a file, not injected into a
client's application page.

Call `thread/resume` with `{"threadId":"<pi-session-id>","limit":40}` to
reopen the original Pi session in its saved working directory. The result's
`thread.turns` includes the newest page of saved turns on the active
branch. If `hasMore` is true, call `thread/history/read` with that
thread ID and `before` as the cursor. `thread/unload` and
`thread/archive` close the process without deleting Pi's saved session.

To copy the saved branch in the same workspace, call `thread/branch` with
`{"threadId":"<pi-session-id>"}`. Add `"fromTurnId":"<saved-user-turn-id>"`
to start immediately before that user message. For an idle, loaded session,
`thread/branch_points` with `{"threadId":"<pi-session-id>"}` returns
`{"points":[{"turnId":"<saved-user-turn-id>","text":"Earlier prompt"}]}`
using Pi's list of eligible prompts. Use one of those IDs, not the
provisional ID returned by a live `turn/start`. When
branching before a message, the result includes its text as `prompt` so
clients can offer it for editing; Roder does not resend it automatically.
If the original prompt included inline images, the response also includes
them in `images`, using the same `image_url` field as saved user messages.
They are returned separately from the child thread's history.
The result includes a new `thread`, which is live and has a different ID
from its source. Pi may not create a file for an empty branch until it
receives a prompt. Branching an active turn or branching outside Bypass
mode fails with `-32000`; a Pi extension can also cancel the operation.
For saved branches, `parentThreadId` remains available on list, read, and
resume when the parent still exists in a discovered Pi session directory.

To inspect the native tree of an idle, loaded Pi thread, call
`thread/session_entries` with `{"threadId":"pi-session-id","limit":100}`.
The result has `threadId`, `leafId` (null for an empty session), `entries`,
and `nextCursor` (null at the end). Each entry has `id`, `parentId`,
`kind`, and `timestamp`, and can also have `role` or a
`labelUpdate` with `targetId` and `label` (null clears the label).
Assemble branches from the parent links; entries include abandoned
branches and pre-compaction history. Message bodies, provider data, tool
payloads, and extension records' contents are not returned. Pass a
`nextCursor` as `cursor` to continue; the default limit is 100 and the
maximum is 200. Unloaded or active sessions and invalid cursors return
`-32000`.
`thread/fork` is a separate Git-worktree operation.

### Native persistence

- `thread/list` and `thread/read` use persisted threads first and in-memory
  protocol threads as a fallback.
- Lifecycle records are extension state scoped to a turn. JSONL persistence
  appends and syncs them in the thread's `extension_state.jsonl`; the
  PostgreSQL session store appends them to its tenant-scoped extension-state
  table. Both stores retain historical records, while `thread/read` returns
  only the latest valid record per turn.
- JSONL loading skips malformed extension-state lines, logs a local warning,
  and reports the redacted count through `lifecycle.corruptRecordCount` without
  making the enclosing thread unreadable. Other thread metadata/event
  corruption can still make a thread unreadable according to that store's
  normal validation rules.
- `providers/select`, `settings/set_web_search`, `settings/set_shell`,
  `settings/set_default_mode`, `settings/set_model_context_window`, and
  `settings/set_file_backed_dynamic_context`
  persist only when the app-server instance enables user-config persistence.
- Workflow import decisions are persisted under `~/.roder/workflow-imports.json`
  unless `RODER_WORKFLOW_IMPORTS_PATH` is set.
- Media artifact storage is configured by `media.artifacts_dir`,
  `RODER_MEDIA_ARTIFACT_DIR`, or the default media directory.
- `media/list` accepts `threadId` but currently filters only by `kind`.
- `thread/start` accepts `ephemeral` but the handler currently does not use it.
- Cursor fields in `thread/list` and `team/list` are reserved and currently
  null.

## Integration Recipes

### Startup and Sidebar Bootstrap

1. Call `initialize`.
2. Call `providers/list` and `model/list`.
3. Call `settings/get`.
4. Call `thread/list` with a reasonable limit.
5. Subscribe to notifications before starting or attaching to active turns.

### Create a Thread and Run a Turn

1. Call `thread/start` with `model`, `modelProvider`, and `cwd`.
2. Wait for `thread/started` or use the returned `thread`.
3. Call `turn/start` with rich text `input`.
4. Consume notifications until matching `turn/completed`.
5. Treat `thread/status/changed` `idle` as the sidebar busy-state clear.

### Resume a Thread

1. Call `thread/read` with `includeTurns: true`.
2. Render `thread.turns[].items` and inspect `lifecycle.records` before
   presenting interrupted work as complete. Treat `recovery_needed` as an
   interrupted/recovery state, not an invitation to resume a prior provider
   stream.
3. Surface `lifecycle.corruptRecordCount` as a non-secret storage diagnostic
   when nonzero.
4. Subscribe to notifications.
5. Use `turn/start` for a new turn or `turn/steer` only when an active turn is
   known.

### Stop Work

1. Call `turn/interrupt` with `threadId`; include `turnId` when the client has
   it.
2. For teammate work, call `team/member/interrupt`.
3. For background tasks, call `tasks/cancel`.

### Run and Collect Teammate Work

1. Subscribe to team notifications before starting a teammate turn.
2. Call `team/member/message` with the selected `teamId` and `memberId`.
3. Append matching `team/member/messageDelta` text to the teammate view.
4. Wait for the matching `team/member/completed` notification.
5. Use `finalMessage` as the terminal worker result and surface `error` when
   present; retain `status` for completed, failed, or interrupted UI state.

### Run a Command with Streaming Output

1. Generate a client-side `processId`.
2. Call `command/exec` with `streamStdoutStderr: true`, `processId`, and an
   absolute `cwd`.
3. Append decoded `command/exec/outputDelta.deltaBase64` chunks by stream.
4. Use `capReached` to mark truncated output.
5. Use the final `exitCode` response as process completion.

### Provider Login and Selection

1. Call `providers/list`.
2. If the desired Codex provider has `authType: "oauth"` and
   `authenticated: false`, call `auth/codex/login`.
3. Call `providers/list` again or `auth/codex/status`.
4. Call `providers/select` with provider, model, and optional reasoning.

### Roadmaps

1. Call `roadmap/list` to discover plans.
2. Call `thread/roadmap/open` with `{ "path": "roadmap/20-roadmapping-mode.md" }`.
3. Call `roadmap/read` or `roadmap/validate` to render document state.
4. Use `roadmap/task/update` with an `evidence` string before setting `checked: true`.
5. Use `roadmap/thread/attach` or `thread/attach` to connect existing threads.
6. ACP roadmap methods are not advertised; unsupported ACP roadmap requests return JSON-RPC method-not-found.

### Review a Change and Publish Findings

1. Ensure the thread has no active turn (`review/start` rejects otherwise).
2. Call `review/start` with `{ "threadId", "target": { "kind": "baseBranch", "branch": "main" }, "delivery": "detached" }`.
3. Wait for `review/completed` matching the returned `reviewId`; render
   `output.findings`.
4. Call `review/publishers/list` to pick a publisher (skip when only one is
   installed or `[review].default_publisher` is set).
5. Call `review/publish` with `dryRun: true` and inspect `payloadPreview` plus
   `skipped`.
6. Repeat without `dryRun`, passing `findingIndexes` for the subset the user
   kept, and read `url` from the result.

### Memories

1. Call `memory/provider/list` to show available embedding providers.
2. Optionally call `memory/provider/set`.
3. Use `memory/save` or `memory/update` for durable facts.
4. Use `memory/query` for search.
5. Use `memory/recall/preview` when preparing citations for a specific
   thread/turn.

## Maintenance Checklist

When changing the app-server surface, update this document after checking:

- `AppServer::handle_request` method registration.
- DTOs in `crates/roder-protocol/src/lib.rs`.
- Handler behavior in `crates/roder-app-server/src/server.rs`,
  `command.rs`, `fs.rs`, and `remote.rs`.
- Notification mapping in `crates/roder-app-server/src/notifications.rs`.
- E2E tests in `crates/roder-app-server/tests/e2e.rs`.
- Auth/config persistence behavior and environment variables.
- Removed methods and explicitly unsupported methods.

## Session storage backends

App-server thread and artifact methods are backend-neutral. The default local backend is JSONL; PostgreSQL can be selected by trusted process configuration (`[sessions]` or `RODER_SESSION_STORE=postgres`). Tenant id is not accepted in public thread or artifact method payloads; PostgreSQL tenant scope is injected by the configured session store.


## ACP session recovery

`roder acp` exposes ACP v1 over stdio. Initialization advertises `loadSession: true`
and `sessionCapabilities: {"resume": {}, "close": {}, "list": {}}`. Session IDs are native
thread IDs; durable recovery uses the configured thread store. The CLI enables
JSONL thread persistence. Embedders using an in-memory runtime can reopen sessions
only while their native thread data remains available.

Load or resume after reconnecting and initializing:

```json
{"jsonrpc":"2.0","id":2,"method":"session/load","params":{"sessionId":"thread-123","cwd":"/absolute/project","mcpServers":[]}}
```

Load sends `session/update` notifications for persisted user/assistant messages,
reasoning and tool calls, in conversation order, before responding with current
`modes` and `configOptions`.
Message IDs come from the native history. Tool replay includes the original call
and its stored result. Native compaction summaries and errors are replayed as
assistant text; native diagnostic rows have no ACP conversation equivalent.
For native histories containing images, replay preserves their URLs as user
resource links. No tools are re-executed during replay.

Use the same parameters with `method: "session/resume"` to restore context without
history notifications. Both operations require authentication when configured,
reject a cwd that differs from the stored directory, and reject unsupported
additional roots or MCP bindings that differ from the stored tool specifications. A busy
session cannot be reopened. Unknown IDs return `-32002`; invalid parameters or
overlapping session operations return `-32602`.

Close a session:

```json
{"jsonrpc":"2.0","id":3,"method":"session/close","params":{"sessionId":"thread-123"}}
```

Close uses `thread/unload` and waits for the active prompt handler to finish
forwarding final updates, then detaches the ACP mapping and returns `{}`. An
interrupted prompt returns `stopReason: "cancelled"`. Pending
permission callbacks are cancelled when the prompt terminates. The conversation
remains on disk for a later load/resume; prompt calls against a detached ID fail
until it is reopened. Closing an unknown or detached ACP ID returns `-32002`.
Cleanup failures retain the mapping for retry and return a server error.

### ACP prompt terminal results

`session/prompt` streams `session/update` notifications before its JSON-RPC
response. Successful responses contain the ACP `stopReason`; cancellation
returns `{"stopReason":"cancelled"}` rather than an error.

A failed native turn instead returns `-32603`, even if partial output was
already streamed:

```json
{"jsonrpc":"2.0","id":4,"error":{"code":-32603,"message":"Inference provider failed","data":{"threadId":"thread-123","turnId":"turn-456","error":{"message":"Inference provider failed"}}}}
```

The message and `data.error` come from the native turn error. If there is no
nonempty native error message, the message is `"Roder turn failed"`;
`data.error` may be null. This code is distinct from ACP's authentication error
(`-32000`). The session remains available for another prompt.

The adapter waits for native turn teardown before settling the prompt, so an
immediate follow-up cannot steer an already-finished turn. If teardown does not
finish within 30 seconds, the prompt returns `-32603` rather than claiming
success. Streamed text or tool activity alone is not a terminal success signal.

These methods follow the [ACP v1 session lifecycle](https://agentclientprotocol.com/protocol/v1/session-setup).
Model/mode selection, image prompts, MCP transports and host instructions are
documented in [ACP integration](../roder-acp.md). Session deletion and additional
roots remain unsupported.

The workspace daemon exposes `desktop/pairing` to its pinned local controller. See the [desktop daemon transport contract](remote.md#desktop-daemon).
