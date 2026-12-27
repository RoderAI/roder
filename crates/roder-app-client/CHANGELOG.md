## 0.2.3 (2026-12-27)

### Fixes

#### Move to roder-config and roder-core 0.8

These releases use the 0.8 config and core crates, which drop the "workflow" trigger word. In Flash, prompts that mention "workflow" are sent normally; use `/workflow <task>` to plan one.

## 0.2.2 (2026-12-24)

### Fixes

#### Make the runtime crates publishable to crates.io again

`roder-sandbox`, `roder-roadmap` and five other crates kept version 0.3.0 after moving to `roder-api` 0.5, so the 0.3.0 on crates.io did not work with current Roder crates. They are now 0.4.0. Every package README links to roder.sh.

## 0.2.1 (2026-12-14)

### Features

- Run Roder inside ComputeSDK sandboxes and attach Flash over the private RPC stream. Manage sandbox lifecycles through MCP and use the remote workspace for agent work.

## 0.2.0 (2026-12-14)

### Breaking Changes

#### Reduce memory and background activity in Roder Flash

Flash and its persistent daemon share event payloads across readers and reserve less memory for idle threads. Idle tabs wake on input and server activity. Streaming still saves every event, while the searchable history index catches up in batches and before reads.

Rust callers that name the event subscription type should use `roder_api::events::EventReceiver`. Its `recv` and `try_recv` methods return owned envelopes. Read-only consumers can use `recv_shared`. The native window input sender now uses Tokio's unbounded channel. The app-server wire format is unchanged.

### Fixes

#### Connect Flash to Boat and SSH machines

Choose **Sandboxes → Boat** from the project switcher to sign in, manage private machines, and attach a Flash workspace. Set up the current GitHub project on a Boat machine or SSH host without copying local credentials.

## 0.1.1 (2026-12-13)

### Features

#### Build the TUI independently of the app server

Move the shared client into `roder-app-client` so server-only changes no
longer require recompiling the TUI. Use `make install-fast` for incremental
local builds with less optimization. `make install` still builds for release.
Explicit `TuiApp` type annotations now require a client type, and remote
panel constructors take `Option<Arc<dyn RemoteHost>>`.
