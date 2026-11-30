## 0.4.0 (2026-11-30)

### Breaking Changes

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

## 0.1.1 (2026-06-24)

### Features

#### Manage external web-search providers from the TUI

Extend the "Web search provider" settings submenu to list the external provider
router options (firecrawl, tavily, perplexity, parallel, synthetic) alongside
the hosted modes, showing each provider's enabled and API-key-configured status
and the active selection. Selecting an external provider persists
`[web_search] mode = "external"`, the chosen `provider`, and enables that
provider's sub-section in user config (applies on restart).

The same hosted modes and external providers are also selectable from the
`Ctrl+P` command palette, and both the menu and palette fall back to reading
providers directly from user config when app-server settings are unavailable.

`settings/get` and `settings/set_web_search` now report the external-router
snapshot via `WebSearchSettings { external_enabled, external_provider, providers }`
and accept an optional `external_provider` selection. New `roder-config`
helpers (`save_web_search_external_provider`, `WebSearchConfig::provider_configured`,
`WebSearchConfig::router_snapshot`, `web_search_router_snapshot`) back the
persistence, status checks, and config-only fallback.

Synthetic web search now auto-configures from the synthetic inference provider:
because both share `SYNTHETIC_API_KEY`, pasting the synthetic provider key
(`providers/configure`) makes the synthetic search provider report as
`key configured`, enables its `[web_search.synthetic]` sub-section, and lets it
resolve the borrowed key at runtime — no separate web-search key entry needed.

## 0.1.0 (2026-06-22)

### Features

#### Synthetic web search provider

Add a first-party web search provider backed by Synthetic's `/v2/search` HTTP API. The crate exposes a `SyntheticSearchExtension` whose manifest declares the `synthetic-search` tool provider, the `network.api.synthetic.new` capability, and the `SYNTHETIC_API_KEY` secret. It produces a canonical `web_search` tool when installed through `roder-ext-web-search` and a namespaced `synthetic_search` tool when `namespaced_tools = true`. Configuration is sourced from `[web_search.synthetic]`, `SYNTHETIC_BASE_URL`, and `RODER_SYNTHETIC_BASE_URL`, never from OpenAI/Anthropic variables.

#### Synthetic search offline normalization

Normalize Synthetic `/v2/search` responses into the canonical `WebSearchResponse` shape used by every other Roder search provider. Map `results[].{url,title,text,published}` into `WebSearchResult` (with extra fields preserved under `metadata`), preserve the raw response for debugging when configured, and redact API keys from any surfaced error messages.
