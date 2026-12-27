## 0.3.4 (2026-12-27)

### Fixes

#### Move to roder-config and roder-core 0.8

These releases use the 0.8 config and core crates, which drop the "workflow" trigger word. In Flash, prompts that mention "workflow" are sent normally; use `/workflow <task>` to plan one.

## 0.3.3 (2026-12-24)

### Fixes

#### Make every crate publishable to crates.io

Fifteen crates kept their version after moving to `roder-api` 0.5, so the releases on crates.io did not work with current Roder crates. They get a new breaking version. The crates.io release of `roder-ext-cua` leaves out the embedded macOS desktop driver, which is not on crates.io; Roder from npm and Homebrew still includes it. `roder-automations` now builds on its own.

## 0.3.2 (2026-12-15)

### Fixes

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

## 0.3.1 (2026-12-14)

### Fixes

- Guide agents to inspect live app and Simulator windows with built-in computer use when enabled. Filter windows by app or title, keep window IDs inline on busy desktops, and report missing macOS permissions.

## 0.3.0 (2026-12-13)

### Breaking Changes

#### Embed Cua Driver 0.75.4 in Roder on macOS

Local computer use no longer requires CuaDriver.app. Remove local `program` and `socket_path` settings and grant desktop permissions to the host running Roder. Remote Linux runner setup is unchanged.

## 0.2.2 (2026-12-10)

### Fixes

#### Remove the experimental Zerolang integration

Roder no longer ships the `roder zerolang` command, `zerolang_*` tools,
`zerolang` Cargo feature, or `zero-coder-edits` distribution profile. The
standalone Zero compiler and existing project files are unchanged.

## 0.2.1 (2026-11-27)

### Fixes

#### Configure GPT and Codex context windows from TUI Settings

Use 500k-token default working context windows for GPT models that support
them. Add a persisted `model_context_window` preference with a numeric TUI
editor and reset-to-default action. Clamp each model's effective window to
its supported maximum and apply the same budget to context counters and
runtime compaction.

Rust integrators must rebuild against the updated Config, RuntimeConfig,
and settings response structs, which add the optional context-window
preference. Release their compatible reverse dependencies together.

## 0.2.0 (2026-10-27)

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

## 0.1.3 (2026-10-25)

### Fixes

#### Refresh PNG, notification, and textarea dependencies

Update png, notify-rust, and tui-textarea to their current crates.io releases. PNG captures now treat an unbounded decoded size as too large.

## 0.1.2 (2026-10-21)

### Features

#### Launch installed macOS applications through Cua Driver

Expose bundle-ID-only application launch under the existing desktop policy and
shared physical desktop fence. Launch invalidates native and browser grounding;
subsequent input requires a fresh exact-window observation. Linux toolsets are
unchanged and uncertain launch requests are never retried.

## 0.1.1 (2026-10-09)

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
