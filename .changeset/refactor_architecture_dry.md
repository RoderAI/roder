---
roder: patch
roder-api: major
roder-app-server: minor
roder-codex-auth: patch
roder-commands: patch
roder-config: major
roder-configure: major
roder-core: major
roder-edit-core: patch
roder-evals: patch
roder-ext-anthropic: minor
roder-ext-antigravity-backend: patch
roder-ext-claude-code: patch
roder-ext-claude-code-backend: patch
roder-ext-codex-backend: patch
roder-ext-cursor: patch
roder-ext-deepseek: patch
roder-ext-firecrawl-search: major
roder-ext-fireworks: patch
roder-ext-gemini: major
roder-ext-git: patch
roder-ext-google-embeddings: patch
roder-ext-google-images: patch
roder-ext-google-speech: patch
roder-ext-honcho: patch
roder-ext-hopper: patch
roder-ext-inference-router: patch
roder-ext-jev: patch
roder-ext-jsonl-thread-store: patch
roder-ext-kimi-code: patch
roder-ext-knowledge-md: patch
roder-ext-memory: patch
roder-ext-openai-chat-completions: major
roder-ext-openai-embeddings: patch
roder-ext-openai-images: patch
roder-ext-openai-responses: major
roder-ext-openai-speech: patch
roder-ext-opencode: patch
roder-ext-openrouter: patch
roder-ext-parallel-search: major
roder-ext-perplexity-search: major
roder-ext-pi-backend: patch
roder-ext-process-host: patch
roder-ext-roder-cloud: patch
roder-ext-runner-blaxel: patch
roder-ext-runner-hosted-common: minor
roder-ext-runner-sprites: patch
roder-ext-subagents: patch
roder-ext-synthetic: patch
roder-ext-synthetic-search: major
roder-ext-tavily-search: major
roder-ext-vertex: major
roder-ext-web-search: patch
roder-ext-xai: patch
roder-ext-xiaomi-mimo: patch
roder-ext-zeroentropy-embeddings: patch
roder-extension-host: patch
roder-http-kit: minor
roder-protocol: minor
roder-skills: patch
roder-tasks: patch
roder-theme: patch
roder-tools: minor
roder-tui: patch
roder-web-search: minor
---

# Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.
