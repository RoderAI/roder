# Agent backends

Roder's default backend runs Roder's own inference and tool loop. A complete
agent backend owns its own conversation, inference, tools, and policy. Backend
extensions register an `AgentBackend` service in the extension registry. Roder
app-server maps its existing thread, turn, event, and approval API to the
selected backend. Clients, including the existing Roder TUI, continue to use
the Roder protocol.

## Switching backends in the TUI

Models across all backends use canonical `<backend>/<provider>/<model_id>`
references (for example `roder/openai/gpt-6.3-astra`, `codex/openai/gpt-6.3-astra`,
`claude-code/anthropic/sonnet`, `pi/anthropic/claude-sonnet-4-5`, or
`antigravity/google/<model_id>`).

You can switch backends in three ways:

- Press Ctrl+P and choose **Agent backend** (or pick a `Switch backend -> <id>`
  row in **Ctrl+P > Models**) to switch between Roder, Codex, Antigravity,
  Claude Code, and Pi.
- Run `/backend` to open the backend picker directly, `/backend <id>` to switch
  backends, or `/backend <backend>/<provider>/<model_id>` to switch to a
  specific backend model.
- Run `/model <backend>/<provider>/<model_id>`: if `<backend>` matches the
  active backend, Roder switches models live in-session; if `<backend>` is
  different, Roder relaunches directly into that backend on that exact model.

A backend is bound when the app-server starts, so switching backends restarts
Roder with `--model <backend>/<provider>/<model_id>` (when a target model was
given) or `--backend <id>`, keeping other flags such as `--yolo` and
`--config-dir`. The restart drops `resume` because threads belong to a backend.
Antigravity runs its guided setup on first use. A running turn must finish or
be interrupted first. The menu lists only backends built into the running
binary; Antigravity needs the `antigravity` Cargo feature, which the released
`base` build leaves out (see [Distributions](distributions.md)).

## Pi

Install the [Pi coding agent](https://pi.dev/) so `pi` is on your `PATH`.
Open `pi` and use `/login`, or configure a provider in Pi. Roder uses Pi's
credentials and model catalog, not credentials from Roder's native providers.
This adapter was developed against Pi 1.7.0's `--mode rpc` protocol.

```sh
roder --backend pi --yolo
roder --model pi/anthropic/claude-sonnet-4-5 --yolo
roder app-server --backend pi --yolo
```

Launching with `--yolo` starts in Roder's Bypass mode; you can also select
Bypass in the TUI before sending. Pi owns its tools and runs with your account's
permissions. Since Roder cannot enforce approvals or sandboxing in Pi, Pi
turns are rejected in other Roder policy modes. Pi still applies its own
project-trust settings; Roder does not pass `--approve`.

The normal Roder composer and timeline support text and inline image prompts,
streaming text, tool output, token usage, steering, and interruption. Models
are identified by canonical `pi/<provider>/<model-id>` references (for example
`pi/anthropic/claude-sonnet-4-5`). The model and thinking level shown
by Roder update when a Pi extension changes them and the turn finishes.
Pi extension commands and tools can
open choice, confirmation, text, and multiline editor dialogs in Roder.
Pi extensions can also show notices, footer status, and text widgets, set
the terminal title, and suggest text when the composer is empty.
Terminal-only extension interfaces still require Pi's own TUI.

Roder displays Pi's streamed thinking separately from answer text. Pi
manages automatic context compaction with its own settings. In Bypass mode,
use `/compact [instructions]` while idle to ask Pi to compact manually.
The slash-command picker also lists Pi's loaded extension commands, prompt
templates, and skills. Roder shortcuts retain their names; Pi commands
selected during a turn are queued to run when it finishes.

Use `roder --backend pi resume` or the TUI's thread picker to reopen a saved
Pi conversation in its original workspace. Roder reads Pi's own JSONL
history, including text, inline images, visible thinking, and tool results
on the saved branch. The thread picker uses Pi's display name when set,
without replacing the first-prompt preview. Discovery checks Pi's
default session tree and the effective custom session directory for the
Roder process's working directory. Unloading or archiving a session in
Roder does not delete the Pi file. If Pi exits mid-turn, Roder ends the
turn and shows the partial output. Reopen the saved conversation from the
thread picker to reconnect; only history already saved by Pi is restored.

Use `/branch` in the TUI to search Pi's eligible prompts and branch before
a selected one. Choose **Clone entire conversation** or run `/branch clone`
to copy the full history. `/branch <saved-turn-id>` selects a prompt
directly. The original stays open in the same workspace.
The TUI puts the prompt and its saved images in the composer for editing
without sending them.
Unlike Roder's `/fork`, this does not create a Git worktree.
Use `/rename <name>` to change the current Pi conversation's display name.
Use `/stats` while idle to see Pi's cumulative usage, estimated cost, and
current context-window estimate.
Use `/queue-mode` while idle to inspect Pi's queue delivery modes, or
`/queue-mode follow-up all` and `/queue-mode steering one-at-a-time` to
change them. These settings do not alter the TUI's local prompt queue.
Interrupting a Pi turn restores unsent native queue text to the composer
after any existing draft. Pi does not return queued attachments.
Use `/queue-clear` during a Pi turn to get the same text back without
interrupting the turn.
The footer shows Pi's pending steering and follow-up counts separately
from the TUI's local queue.
Use `/pi-automation` to inspect automatic compaction and retry, or
`/pi-automation compaction off` and `/pi-automation retry on` to change
them while idle. Pi saves these settings for future sessions.
Use `/export <file.html>` while idle to save a Pi-generated transcript
locally. Roder does not overwrite an existing file.

## Claude Code

Run the installed interactive Claude Code CLI through Roder's normal composer
and timeline:

```sh
roder --backend claude-code
roder --model claude-code/anthropic/haiku
roder --backend claude-code --yolo
```

Sign in using the installed `claude` CLI. Set
`RODER_CLAUDE_CODE_CLI_PATH` to select another installation. Roder owns a
private PTY and terminal emulator for the interactive process. The composer,
assistant text, tool activity, workspace trust, permission requests, and
supported Claude questions appear in Roder's own UI. The backend runs without
a tmux installation or user tmux configuration.

The model picker uses the catalog from the installed Claude CLI, including
Fable when your CLI and account offer it. The effort picker shows the levels
supported by that model; **Auto** leaves the choice to Claude. Change either
setting between turns without changing your global Claude defaults or
discarding the conversation.

Send a correction from Roder's composer during an active turn to steer
Claude without interrupting it. Claude queues the correction and decides
when to read it. Steering accepts text only and is unavailable while Claude
is waiting for an approval or answer, or when its native composer has a draft.

Roder maps `--yolo` to Claude Code's `bypassPermissions` mode. Use
`--mode plan` for plan mode or `--mode accept_edits` for accepted edits.
Claude owns its tools, login, and workspace configuration. Complete CLI
sign-in separately when Claude has not authenticated on the host. Roder displays Claude's
actual spinner wording and reports main-conversation input and output tokens
when the native transcript includes usage. Cache reads and writes are
included in input and available separately in the API.

In Claude mode, `/workflows` opens Claude's Dynamic workflows menu.
`/tasks`, `/agents`, and `/subagents` open Claude's Background view for its
subagent activity. Open either menu from the idle composer. Use the menu's
own navigation keys and Esc to return to chat.

Use `roder --backend claude-code resume` to pick a saved conversation, or pass
a Roder thread ID after `resume`. Roder saves its structured turn history in
the active Roder config directory. Claude resumes its own native context in
the private PTY.

Desktop can launch `roder app-server --backend claude-code` and use the
[standard conversation API](app-server/api.md#claude-code-backend). The
optional terminal diagnostic methods can inspect a native menu that requires
Claude-specific controls.

```sh
make build
python3 scripts/roder-claude-terminal-smoke.py --binary bin/roder
python3 scripts/roder-claude-terminal-smoke.py --binary bin/roder --live
```

The app-server scenario can run with `--api-only`. tmux is used as the
outer TUI test driver when that check is enabled. Live mode sends short
inference prompts with bypass permissions in a temporary workspace.

## Codex

Start a Codex-backed Roder session:

```sh
roder --backend codex
```

Select a Codex model or resume a Codex thread by its id:

```sh
roder --model codex/openai/gpt-6-sol
roder --backend codex resume <codex-thread-id>
```

Roder spawns `codex app-server` from `PATH` in the current directory and speaks
the app-server JSONL protocol over its private stdio stream. Codex must be
installed and signed in. The existing Roder UI handles streamed messages,
tool activity, command output, file edits, token usage, and approval dialogs. Roder's policy mode maps to
Codex's approval and sandbox policy: Default uses on-request/workspace-write,
AcceptAll uses never/workspace-write, Plan uses on-request/read-only, and
Bypass uses never/danger-full-access. Codex's own configuration still supplies
other settings.

The same backend works through Roder's app-server:

```sh
roder app-server --backend codex
```

An app-server client continues to call Roder's `thread/start`, `turn/start`,
`turn/steer`, and `turn/interrupt` methods and receives Roder notifications.
Roder's model picker reads Codex's `model/list`; saved threads come from Codex's
`thread/list` and `thread/resume`.

The `roder-ext-codex-backend` crate translates Codex's thread, turn, item, and
approval messages to Roder's backend protocol. Other agent runtimes can
implement the same interface without joining Roder's inference provider or tool
registry. Codex client actions beyond command approvals, file-change approvals,
permission grants, and option-based user questions currently receive an explicit unsupported-method
response, so the turn fails instead of waiting indefinitely for an answer.

## Google Antigravity subscriptions

Antigravity runs as an official ACP agent backend, using the same `agy acp`
integration approach as T3 Code. This is not the Gemini API-key inference
provider: Antigravity owns inference, tools, and its conversation state, while
Roder supplies the UI and app-server protocol. Roder's native tools and inference
extensions do not run inside an Antigravity-backed conversation.

Start Roder with the Antigravity backend:

```sh
roder --backend antigravity
```

If the official CLI is missing, Roder opens a setup wizard before initializing
the chat:

1. **Install:** press Enter to authorize a managed, per-user download from
   Google's official release service. Roder checks the published SHA-512,
   safely extracts the executable, and verifies its version before activation.
   No sudo, shell installer, or system PATH edit is needed.
2. **Sign in:** press Enter to continue through the official Google account
   flow. Roder temporarily restores the normal terminal so `agy acp --login`
   can show its URL and accept the temporary code without Roder intercepting it.
3. **Verify:** Roder checks account access and discovers the available models.
   Press Enter when ready to continue into the chat.

The wizard shows download progress; Escape cancels setup, and `r` rechecks
installation/account status. Downloads start only after consent. Allow at least
1.25 GiB for the runtime and temporary extraction. Errors can be retried without
discarding a working managed installation.

A Roder-managed runtime is preferred when installed; otherwise an existing
`agy` on PATH is reused. Managed files live under Roder's config directory
(`RODER_CONFIG_DIR`, then `RODER_DATA_DIR`, then `~/.roder`). The same runtime is
used for chat and these explicit account commands:

```sh
roder auth login antigravity
roder auth status antigravity
roder auth logout antigravity
```

Piped/noninteractive startup and app-server clients never initiate an install or
interactive login; run the TUI setup first. An already-authenticated runtime
skips the wizard.

To run only setup without opening a conversation, use `roder setup antigravity`.

The login command delegates to `agy acp --login`, keeping credentials in the
official CLI's credential store. Like T3 Code, Roder selects the CLI's
SSH-style terminal sign-in and file-backed credential mode consistently for
both login and agent sessions. It does not read T3 Code's private profiles,
extract Google tokens, or treat a Gemini API key as a subscription. An IDE,
T3 Code, or standalone local-keyring login can use a different credential store;
use `roder auth login antigravity` for this integration rather than assuming
those logins are shared. Ambient Google/Gemini API credentials are removed from
the child process so they cannot silently switch the personal-subscription flow
to API billing.

Models are discovered from the signed-in Antigravity account, not a hard-coded
Gemini catalog. Choose a model in Roder's model picker, or pass its exact
account-provided ID:

```sh
roder --model 'antigravity/google/<model-id>'
roder app-server --backend antigravity
```

For full access without native Antigravity permission prompts:

```sh
roder --backend antigravity --yolo
```

When the thread starts in Roder's Bypass mode, its ACP process receives
`--dangerously-skip-permissions`. Default, AcceptAll, and Plan launches do not
receive that flag. A process launched with native permission bypass cannot
later tighten its policy in place: start a new thread/session in the safer mode.
Switching a normally launched session to Bypass uses Roder's host-side approval
handling instead.

App-server clients continue to use Roder's `providers/list`, `model/list`,
`thread/start`, `turn/start`, `turn/interrupt`, and approval methods. The active
backend ID is `antigravity`, and models are grouped under their upstream
provider (for example `google` or `anthropic`), yielding canonical
`antigravity/<provider>/<model_id>` references. Missing sign-in or subscription
access is reported as an error rather than falling back to another provider or
an API key.

Session listing and resume depend on the installed agent's advertised ACP
capabilities. Archiving stops Roder's active Antigravity process; it does not
delete the official CLI's saved conversation, which may still appear in that
agent's session listing.

### Validation

The backend crate includes offline protocol tests using a fake ACP subprocess.
These cover the adapter without Google credentials. Its ignored live test
requires an installed and signed-in `agy`; run it explicitly after login:

```sh
cargo test -p roder-ext-antigravity-backend
RODER_LIVE_ANTIGRAVITY=1 cargo test -p roder-ext-antigravity-backend --test live -- --ignored --nocapture
RODER_LIVE_ANTIGRAVITY=1 cargo test -p roder --test antigravity_backend_process -- --ignored --nocapture
```

The live tests use your subscription allowance. The process-level test runs the
real Roder app-server and installed Antigravity runtime in an isolated temporary
workspace. A passing mocked test does not prove that a Google account has
subscription access.

External agent backends are currently supported by Roder's TUI and app-server,
not `roder exec` or Roder's editor-facing `roder acp` server. Those commands
reject an external `--backend` instead of silently using native inference.
