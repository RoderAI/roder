## 0.3.2 (2026-12-07)

### Fixes

- Disable nonessential Claude Code CLI background traffic and duplicate session-title side calls by default, and defer `git status` in entrypoint context planning until prompt tokens match workspace files.

## 0.3.1 (2026-12-07)

### Fixes

#### Propagate per-thread workspace cwd and enable ToolSearch in Claude Code provider

Pass the active thread workspace directory through `RuntimeHints` so `roder-ext-claude-code` loads project `CLAUDE.md` and `.claude/rules` from the thread's repository, enable Claude Code `ToolSearch` so MCP tool schemas load on demand instead of eagerly on every turn, render clean transcript text instead of Rust `Debug` structs, and require prompt or workspace signal before suggesting entrypoint files.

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
