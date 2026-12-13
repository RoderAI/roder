# Roder App-Server Protocol

Roder's app-server contract uses protocol thread, turn, item, model,
filesystem, and command method names. This is the canonical app-server surface
for app, TUI, CLI, SDK, and sibling clients.

With `roder app-server --backend codex`, the same methods and notifications
drive Codex's app-server agent runtime. Roder translates thread and turn
operations, streamed messages and tool output, file edits, token usage, and
approval requests at this boundary. See [Agent backends](../agent-backends.md)
for backend selection and policy mapping.

`roder app-server --backend antigravity` uses the same Roder client contract
with Google's official `agy acp` runtime and personal subscription login.
Its backend ID is `antigravity`, models are grouped under their upstream
provider (for example `google` or `anthropic`), and available models come from
the signed-in account (`antigravity/<provider>/<model_id>`). See
[Agent backends](../agent-backends.md#google-antigravity-subscriptions) for
prerequisites and the distinction from Roder's Gemini API-key provider.

`roder app-server --backend claude-code` launches an interactive Claude Code
CLI in a Roder-owned PTY. Its backend ID is `claude-code` with upstream
provider `anthropic` (`claude-code/anthropic/<model_id>`). Use the same thread,
turn, item, approval, and question contracts as the Roder TUI. The optional
terminal endpoints are for Claude-specific diagnostics. See the
[Claude Code backend API](api.md#claude-code-backend).

`roder app-server --backend pi` delegates to the installed Pi CLI in JSONL
RPC mode. Its backend ID is `pi` and models are grouped by their Pi upstream
provider (`pi/<provider>/<model_id>`). See [Pi](../agent-backends.md#pi) for
setup and the Bypass policy requirement.

## Required Client Methods

| Method | Client caller | Roder backing behavior | Notes |
| --- | --- | --- | --- |
| `initialize` | startup handshake | Return app-server status, capabilities, cwd, active model, and provider metadata. | Startup entrypoint. |
| `thread/start` | new chat | Create a Roder thread with typed `selection` or legacy `model`, optional `modelProvider`, optional `reasoning`, required absolute `cwd`, and `ephemeral`. | Returns a protocol `Thread` with `selectionMode`; missing, empty, or relative cwd is rejected. |
| `thread/list` | sidebar bootstrap/refresh | List persisted Roder threads as stable protocol `Thread` objects. | Pagination cursors are reserved. |
| `thread/resume` | thread switch | Resume a persisted thread with an initial bounded page. | Returns `thread`, lifecycle, and a cursor for `thread/history/read`. |
| `thread/history/read` | older history | Fetch a bounded page using the previous page's `before` cursor. | Chronological items. Merge using turn and item IDs. |
| `thread/read` | snapshot inspection | Read stored metadata or the complete transcript when `includeTurns` is true. | Returns `thread: null` when missing, plus the latest durable lifecycle record per turn and a redacted corrupt-record count. |
| `thread/rename` | rename | Set the saved name of an idle thread. | Returns the trimmed name. |
| `thread/branch` | fork conversation | Copy user messages and final answers in the same workspace. | Returns a new `thread` and emits `thread/started`. |
| `thread/move` | move to project | Select another registered workspace and optional root for future turns. | Returns the new `cwd` with the same thread ID. |
| `thread/archive` | archive | Archive an idle conversation and release its live state. | `thread/list` no longer returns archived threads. |
| `thread/delete` | delete | Permanently remove saved JSONL data after user confirmation. | Returns `deleted`. Leaves worktrees and project files intact. |
| `turn/start` | send prompt | Start a Roder turn on `threadId`, or queue same-turn steering when a turn is already active. Accepts protocol `input` text blocks and temporary `prompt` fallback. | Emits turn and item notifications for new turns; active-turn steering continues the existing turn. |
| `turn/steer` | steer active turn | Send additional user input to the active turn, enforcing `expectedTurnId` when provided. | Requires an active turn. |
| `turn/interrupt` | stop button | Interrupt the active turn for a thread; `turnId` is optional when there is a single active turn. | Uses the runtime interrupt path. |
| `runtime/drain` | app/TUI shutdown | Stop admitting turns, interrupt locally owned turns, and boundedly drain runtime plus app-server-owned task/process work. | Omitted `timeoutMs` uses the effective lifecycle policy (5000 ms by default); explicit values are clamped to 1..45000. Result status is `clean`, `deadline_exceeded`, or `persistence_failed`. |
| `lifecycle/metrics` | lifecycle health dashboard | Read fixed, redacted process-local counters for drain outcomes, lifecycle persistence, restart reconciliation, and provider cleanup proof. | Params are `{}`. It contains no provider, process, thread, turn, command, prompt, or credential identifiers. |
| `model/list` | model picker | Return visible model descriptors with `id`, `name`, `backend`, `modelProvider`, reasoning efforts, and default flags. | Protocol model-picker data (`<backend>/<provider>/<model_id>`). |
| `model/select` | model picker | Select Manual backend/provider/model/reasoning or a configured Auto routing option. | Manual bypasses routing; Auto routes normal turns through the selected router option. |
| `settings/get` | settings bootstrap | Return runtime-global settings, including optional `model_context_window`. | Context-window value is the configured override, not the effective per-model window. |
| `settings/set_model_context_window` | context-window setting | Set a positive `model_context_window` token count; null or omitted resets the catalog default. | Applies on the next native OpenAI/Codex GPT request or next new delegated Codex turn, not active-turn steering; capped at the model's supported maximum, with compaction following the effective window. |
| `workspace/files/status` | file tree/search bootstrap | Read app-server-owned file-index state for a workspace and optional root. | Returns `missing`, `building`, `ready`, `stale`, or `failed`. |
| `workspace/files/rebuild` | file tree/search refresh | Build or refresh the cached workspace file index. | Emits `workspace/files/statusChanged`; cache is keyed by canonical root, not selected root order. |
| `workspace/files/children` | file tree expansion | List registered workspace roots or direct children under a root-relative directory. | Canonical file-tree method; paths are relative and scoped to registered roots. |
| `workspace/files/query` | quick-open and mentions | Ranked fuzzy match over indexed workspace files and directories. | Result limits do not cap the underlying index. |
| `workspace/files/read` | file preview | Read bounded UTF-8 text, binary metadata, or unsupported-encoding metadata for an indexed workspace file. | Use with `rootId` and root-relative `path`. |
| `fs/readFile` | low-level host file read | Read an absolute host path and return base64 bytes as `dataBase64`. | Not the workspace file-preview API. |
| `fs/readDirectory` | low-level host directory read | List direct children of an absolute host directory with `fileName`, `isDirectory`, and `isFile`. | File browsers should not recursively call this; use `workspace/files/children`. |
| `command/exec` | one-off command runner | Run an argv vector with optional absolute `cwd`, env overrides, timeout, output cap, and optional `command/exec/outputDelta` streaming. | PTY, streaming stdin, resize, write, and terminate are deferred. |
| `processes/list`, `processes/get`, `processes/stop`, `processes/stopAll`, `processes/subscribe` | process monitor | Inspect and stop Roder-owned command, task, and remote-runner processes. | Does not enumerate arbitrary host OS processes. |
| `skills/list`, `skills/read`, `skills/setEnabled`, `skills/setExposure` | skills manager | List/read skill descriptors and persist canonical enablement/exposure rules. | Mutating by ambiguous skill name returns an invalid-params error; select by canonical path. |
| `search_index/status`, `search_index/warmup`, `search_index/rebuild`, `search_index/clear` | search-index dashboard | Manage the persistent regex index for a workspace. | Controlled by `settings/set_search_index`; emits `search_index/statusChanged`. |
| `index/status`, `index/rebuild`, `index/search`, `index/readChunk`, `index/proofs/list` | semantic code-index inspector | Build/query proof-verified code chunks and read chunk source only with `includeSource: true`. | Emits `index/statusChanged` after rebuild. |
| `inference/routing/status`, `inference/routing/metrics` | inference routing diagnostics | Inspect latest adaptive routing status, selected-versus-baseline estimates, and regret counters. | Read-only event-derived diagnostics; estimates are not exact provider billing. |
| `retrieval/recommendations`, `retrieval/metrics`, `retrieval/promoted` | retrieval diagnostics | Inspect route recommendations, outcomes, and promoted capability state for a turn. | Diagnostic surface derived from runtime retrieval events. |
| `eval/reports/list`, `eval/report/read` | eval report viewer | List and read bounded markdown reports from `<workspace>/evals/reports`. | Report ids must come from the list response. |
| `team/start` | start an agent team | Create a lead thread plus long-lived teammate threads with `displayMode` `auto`, `in_process`, `tmux`, or `iterm2`. | Team control-plane methods use singular protocol method names. |
| `team/list` | team sidebar/bootstrap | List active or persisted teams as `TeamDescriptor` objects. | Supports optional `limit`; pagination cursors are reserved. |
| `team/read` | attach/split-pane bootstrap | Read a team plus persisted mailbox messages by `teamId`. | Each message includes `kind`: `MESSAGE`, `NEW_TASK`, or `FINAL_ANSWER`. |
| `team/member/start` | add teammate | Add a new long-lived teammate thread to an existing team. | Returns the new `member` descriptor. |
| `team/member/message` | direct message | Start or steer the selected teammate's active turn and persist the mailbox message. | Does not inject hidden text into the lead transcript. |
| `team/member/interrupt` | stop focused teammate | Interrupt only the selected teammate's active turn. | `turnId` is accepted for client bookkeeping; the team member id is authoritative. |
| `team/member/focus` | headless focus acknowledgement | Validate that a member exists and echo the focused member id. | Split-pane focus is TUI-local; headless pane methods return a precise unsupported error. |
| `team/cleanup` | close team state | Remove persisted team state, refusing active members unless `force` is true. | Split-pane backends must close only panes they created. |
| `automations/status` | automation dashboard | Report scheduler enablement, store path, and due/running/leased counters. | Scheduling is app-server-owned and disabled by default. |
| `automations/list` | automation dashboard | List automation definitions for display and management. | Does not enable the scheduler. |
| `automations/runNow` | manual automation run | Queue one immediate automation occurrence through the normal run path. | Uses the same task/thread/turn audit path as scheduled runs. |
| `automations/runs` | automation history | Read run history, including failed and skipped missed runs. | Use `state` filtering for failed, running, or skipped views. |
| `automations/cancelRun` | stop automation run | Cancel a queued or running automation run. | Cancellation is run-id scoped. |

Thread metadata is required to carry an absolute workspace. The app-server
projects that workspace into `Thread.cwd`; it does not synthesize a fallback cwd
from the app-server process when persisted metadata is missing or invalid.

## Required Client Notifications

| Notification | Client reducer expectation | Roder source |
| --- | --- | --- |
| `thread/started` | `params.thread` is a protocol `Thread`; it becomes active and is inserted into the thread list. | Thread creation. |
| `turn/started` | `params.threadId` and `params.turn.id`; busy state becomes true. | Runtime turn start. |
| `item/started` | Full `ThreadItemEvent` envelope with `event.type: "itemStarted"` and a typed `event.item`; creates an in-progress canonical item. | Recorded public item event. |
| `item/agentMessage/delta` | Full `ThreadItemEvent` envelope with `event.type: "itemDelta"` and `delta.type: "agentMessageText"`; appends assistant text to `event.itemId`. | Recorded public item event. |
| `item/reasoning/textDelta` | Full `ThreadItemEvent` envelope with `delta.type: "reasoningText"`; appends reasoning content to `event.itemId`. | Recorded public item event. |
| `item/completed` | Full `ThreadItemEvent` envelope with `event.type: "itemCompleted"` and a typed `event.item`; completes the existing canonical item. Inference routing decisions complete a persisted `routingDecision` item. | Recorded public item event. |
| `turn/completed` | `params.turn.id`; busy state clears when it matches the active turn. Completed, failed, and interrupted turns retain observed `turn.usage` (snake_case counters). | Runtime turn completion. |
| `turn/lifecycleUpdated` | Read `threadId`, `turnId`, and `lifecycle`; render lifecycle state independently of terminal transcript projection. | Runtime lifecycle transition. `interrupt_requested` keeps the thread running with active flag `interrupting`; terminal lifecycle states set the thread idle. |
| `thread/status/changed` | `threadId`, `status`; sidebar status updates. `activeFlags` marks wait states such as `approvalRequired`, `userInputRequired`, and `planExitRequired`. | Runtime active/idle/wait state changes. |
| `thread/approvalRequested` | `approvalId`, `toolId`, `toolName`, `threadId`, and `turnId`; clients should prompt and answer with `thread/resolve_approval`. | Runtime tool policy approval request. |
| `thread/approvalResolved` | `approvalId`, `approved`, `threadId`, and `turnId`; clients clear the approval prompt. | Runtime tool policy approval resolution. |
| `thread/userInputRequested` | `requestId`, `questions`, `threadId`, and `turnId`; clients should prompt and answer with `thread/resolve_user_input`. | Runtime `request_user_input` tool request. |
| `thread/userInputResolved` | `requestId`, `answers`, `threadId`, and `turnId`; clients clear the input prompt. | Runtime user-input resolution. |
| `thread/planExitRequested` | `requestId`, `targetMode`, optional `planSummary`, `threadId`, and `turnId`; clients should prompt and answer with `thread/exit_plan`. | Runtime plan-mode exit request. |
| `thread/planExitResolved` | `requestId`, `approved`, `targetMode`, `resolvedMode`, `threadId`, and `turnId`; clients clear the plan-exit prompt. | Runtime plan-mode exit resolution. |
| `command/exec/outputDelta` | `processId`, `stream`, `deltaBase64`, and `capReached`; appends streamed command output. | `command/exec` with `streamStdoutStderr: true`. |
| `process.started`, `process.output`, `process.exited`, `process.stopping`, `process.stopped`, `process.failed` | Process descriptor/output payloads; refresh process monitor rows and output tails. | Roder process registry. |
| `skills/catalogLoaded`, `skills/configApplied`, `skills/activationResolved`, `skills/indexRendered`, `skills/invoked`, `skills/autoActivated`, `skills/skipped` | Update skills manager or diagnostics panels. | Runtime skills registry and injection paths. |
| `search_index/statusChanged` | `{ status }`; refresh regex search-index state. | Search-index status, warmup, rebuild, clear, and setting changes. |
| `index/statusChanged` | `{ status }`; refresh semantic code-index state. | Code-index rebuild. |
| `retrieval/routePlanned`, `retrieval/routeAccepted`, `retrieval/routeIgnored`, `retrieval/routeFailed`, `retrieval/resultUsed`, `retrieval/discoveryItemPromoted`, `retrieval/promotionSkipped` | Update retrieval diagnostics for a turn. | Runtime retrieval router. |
| `team/started` | `params.team` is a `TeamDescriptor`; clients can render the roster. | `team/start`. |
| `team/member/started` | `teamId` plus a member descriptor; roster grows. | Runtime team member creation. |
| `team/member/statusChanged` | `teamId`, `memberId`, `status`; roster status updates. | Runtime member turn routing. |
| `team/member/messageDelta` | `teamId`, `memberId`, `turnId`, `delta`; append to that member's transcript. | Teammate inference deltas. |
| `team/member/completed` | `teamId`, `memberId`, optional `turnId`, `status`, optional `finalMessage`, and optional `error`; selected teammate becomes idle/completed/interrupted and its terminal result becomes available for synthesis. | Runtime turn completion/interruption. |
| `team/cleanupCompleted` | `teamId`, `forced`; remove local team state. | `team/cleanup`. |
| `automations/runStarted` | `run` with `state: "running"`; show active scheduled work. | Automation worker start. |
| `automations/runCompleted` | `run` with terminal success fields; mark the run complete. | Automation worker completion. |
| `automations/runFailed` | `run` plus `error`; show failed scheduled work. | Automation worker failure. |
| `automations/runSkipped` | `run` plus `reason`; show missed or suppressed work. | Scheduler missed-run/catch-up handling. |
| `automations/needsInput` | `run` plus `error`; prompt that automation could not proceed unattended. | Automation worker approval or user-input wait. |

Automation clients should treat scheduler state as process-local. App clients may
launch an app-server with scheduler enablement; a TUI-local app-server should
only read and manage automations unless explicitly launched with scheduler
flags. See `docs/app-server/automations.md` for method payloads, missed-run
behavior, and lease recovery.

## Turn Lifecycle and Recovery

`thread/read` returns an additive `lifecycle` object even when `includeTurns`
is false:

```json
{
  "records": [
    {
      "threadId": "thread-123",
      "turnId": "turn-123",
      "state": "recovery_needed",
      "cleanup": "unknown",
      "ownership": "runtime_task_only",
      "reason": "runtime_restart",
      "timestamp": "2026-07-17T12:00:00Z"
    }
  ],
  "corruptRecordCount": 0
}
```

States are `running`, `interrupt_requested`, `interrupted`, `completed`,
`failed`, and `recovery_needed`. Cleanup states are `not_requested`,
`requested`, `completed`, `timed_out`, and `unknown`. On a persisted-thread
load, Roder converts a stale `running` or `interrupt_requested` record with no
locally active turn to `recovery_needed`; a client must not render it as a
completed turn or assume a provider stream remains resumable.

`ownership` is `runtime_task_only`, `provider_cleanup_pending`, or
`provider_cleanup_confirmed`. It is a redacted cleanup-proof classification:
only `provider_cleanup_confirmed` means the provider supplied a completion
acknowledgement for its owned cleanup path. It never exposes host process
handles, command lines, credentials, or remote job identifiers.

`corruptRecordCount` is a redacted count of invalid lifecycle extension records
skipped during a tolerant load. It does not contain prompt, command, or secret
content. `lifecycle/metrics` returns process-local fixed counters for drain
outcomes, lifecycle persistence, restart reconciliation, and provider cleanup
proof. It is a native Roder JSON-RPC API; ACP does not advertise an equivalent
lifecycle capability. See `docs/app-server/api.md` for `runtime/drain`,
`lifecycle/metrics`, and storage details.

## Schema Manifest

The current method manifest is checked in at
`schemas/app-server/roder-app-server.v1.json`, and
`schemas/app-server/methods.schema.json` describes the manifest shape. App
and sibling clients that generate low-level method helpers should use those
files rather than scraping `docs/app-server/api.md`.

## Team Display Modes

`displayMode: "in_process"` keeps all members inside one TUI. Shift+Down cycles
lead and teammates, Shift+Up cycles backward where the terminal reports modified
arrow keys, and the composer sends to the focused member's thread.

`displayMode: "tmux"` creates one pane per teammate when `$TMUX` is present and
the configured `tmux` command is available. Each pane runs:

```sh
roder team attach --team <team-id> --member <member-id>
```

`displayMode: "iterm2"` uses `it2` only when `TERM_PROGRAM=iTerm.app` and the
configured command is available. `displayMode: "auto"` prefers tmux, then iTerm2,
then falls back to in-process with a concrete reason. Headless app-server clients
are never forced to use tmux or iTerm2.

## Deferred Follow-On Surface

`command/exec/write`, `command/exec/terminate`, `command/exec/resize`, and PTY
mode are still deferred. Roder returns a precise unsupported or
method-not-found JSON-RPC error for those surfaces rather than silently
accepting a no-op.

## Input Notes

`turn/start` and `turn/steer` should prefer:

```json
{
  "threadId": "thread-id",
  "input": [{ "type": "text", "text": "inspect this repo" }]
}
```

Clients should send `input` blocks for new code. `prompt` remains an accepted
field on the canonical method while richer input blocks are rolled through the
clients.

Model picker clients should call `providers/list` for real providers plus the
`routingOptions` sibling list. Auto options are selected with `model/select`
using `{ "type": "auto", "optionId": "..." }`; they are not fake provider or
model ids.

## Apply-patch generation progress

`item/applyPatch/progress` carries proposed file changes and the patch text while a custom-tool call is generated. `complete` reports whether the patch text is complete; execution and approval remain separate. Requested line fragments are not complete file contents. Actual changes and partial failures are reported by tool completion and `hunk/recorded`. ACP clients receive standard tool-call updates with `rawInput.patch`. See [the API reference](api.md#itemapplypatchprogress) for the payload and interruption behavior.

Native manual compaction is task scoped and requires an idle task. `thread/compact` reports `reason: "turn_active"` when a turn is still running. Opaque compaction windows are persisted as provider state and are replayed intact; see the Responses recovery contract in `api.md`.

## Inference service tiers

`thread/start.serviceTier` persists a thread default (e.g. `"ultrafast"`).
`thread/set_service_tier` updates it for an existing `threadId`; null clears it.
The optional `Thread.serviceTier` field exposes the value in read/list results.
`turn/start.serviceTier` overrides it for one turn. Turn override > thread
setting > provider config. Updates affect subsequent turns; steering does not
change an active turn's captured tier. See [the API reference](api.md#threadset_service_tier).

Thread follow-ups are available through `thread/events/subscribe`,
`thread/events/list`, `thread/events/cancel`, and `thread/events/publish`.
Subscriptions and timers live in the owning runtime and resume idle threads using
normal turn/item notifications. They stop on user interruption, archive, expiry,
or runtime exit. See [thread events](thread-events.md) for the complete contract.

Desktop clients restore open threads through `thread/resume` and retrieve unanswered prompts through a thread-scoped `thread/state` after subscribing to live events.
