## 0.3.2 (2026-12-24)

### Fixes

#### Make every crate publishable to crates.io

Fifteen crates kept their version after moving to `roder-api` 0.5, so the releases on crates.io did not work with current Roder crates. They get a new breaking version. The crates.io release of `roder-ext-cua` leaves out the embedded macOS desktop driver, which is not on crates.io; Roder from npm and Homebrew still includes it. `roder-automations` now builds on its own.

## 0.3.1 (2026-12-22)

### Features

#### Ask a thread to do something on a schedule

Say "do this every 2 hours" or "check CI every weekday at 9" in a Roder Flash thread. Roder saves the schedule with the thread, runs it in the same conversation even with the window closed, and moves the thread to an **Automations** section in the sidebar. Pause or remove it from the thread's menu. The automations API also now opens its default store instead of failing on an unexpanded `~`.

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

## 0.2.1 (2026-10-25)

### Fixes

#### Publish SQLite dependency alignment for registry builds

Release the automations, code index, and memory packages with the workspace's
rusqlite 0.41 dependency. Their previous published versions still require
rusqlite 0.40, which conflicts with the native SQLite linkage used by the
new usage-analytics package.

This makes the existing dependency refresh available to crates.io consumers.
No runtime behavior or previously published tags are changed.

## 0.2.0 (2026-09-26)

### Breaking Changes

#### Release the Responses loop and Codex patch parity improvements as Roder 0.2, including dependent crates built against the new shared API. Isolate config-dependent tests from process environment and saved authentication. Update shell-include coverage to the current Plan process policy.

Breaking change: apply_patch accepts only the canonical patch argument and Codex patch syntax. Crate consumers must rebuild against the new shared API versions.

## 0.1.1 (2026-06-15)

### Fixes

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.
