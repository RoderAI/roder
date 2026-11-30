## 0.3.1 (2026-11-30)

### Fixes

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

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

## 0.1.1 (2026-06-16)

### Features

#### Fireworks AI inference provider

Add the first-party `fireworks` inference provider with account-scoped model ids, Fireworks-specific API-key configuration, OpenAI-compatible Responses transport, offline model metadata, model discovery, and app-server provider-list coverage.
