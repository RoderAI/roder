## 0.1.3 (2026-12-14)

### Fixes

#### Trim production dependencies

Move dependencies used by tests to dev-dependencies and drop the unused `async-stream` dependency from `roder-http-kit`.

## 0.1.2 (2026-12-08)

### Fixes

#### Improve Responses/Codex fidelity, prompt cache isolation, and stdio throughput

- Add `TokenUsage::reasoning_tokens` (`output_tokens_details.reasoning_tokens`) and `RuntimeHints::prompt_cache_retention` to `roder-api` and wire them through `roder-ext-openai-responses` and `roder-ext-codex-backend`.
- Default OpenAI Responses function tools to `"strict": false`, map `ToolChoice::Any` to `"required"`, ensure `include: ["reasoning.encrypted_content"]`, propagate `prompt_cache_key` across subagents and `OpenAiDialect` (`thread_id` fallback), normalize Codex/GPT-6.2+ `stream_turn` instructions to leading `developer` messages, and add Codex HTTP `zstd` request compression, `session_id`, and sticky `x-codex-turn-state` capture/replay.
- Support `"response.done"` and graceful `"response.incomplete"` (`max_output_tokens` -> `Completed { stop_reason: Some("max_tokens") }`) in `roder-ext-openai-responses`, separate header timeout (`RODER_RESPONSES_HEADER_TIMEOUT_MS`) from SSE idle timeout, tune `roder-http-kit` pooled clients (`pool_max_idle_per_host(32)`, `tcp_nodelay(true)`), and coalesce stdio NDJSON stdout in `roder-cli`.

## 0.1.1 (2026-11-30)

### Features

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.
