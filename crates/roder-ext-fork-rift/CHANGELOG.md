## 0.4.0 (2026-12-24)

### Breaking Changes

#### Make every crate publishable to crates.io

Fifteen crates kept their version after moving to `roder-api` 0.5, so the releases on crates.io did not work with current Roder crates. They get a new breaking version. The crates.io release of `roder-ext-cua` leaves out the embedded macOS desktop driver, which is not on crates.io; Roder from npm and Homebrew still includes it. `roder-automations` now builds on its own.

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

### Fixes

#### Run collaboration agents in durable, owned Git worktrees

Add opt-in `workspace_isolation: "worktree"` to `spawn_agent`, persisting creator
and child ownership and routing child turns and coding tools to their isolated
checkout. Reuse owned worktrees on creation retries; refuse adoption or deletion
of external registered worktrees. Keep successful worktrees for review and use
non-force, path-confirmed cleanup with conservative rollback on failed starts.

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
