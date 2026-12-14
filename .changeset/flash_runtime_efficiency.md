---
roder-gpui: patch
roder-tui: major
roder-app-client: major
roder-app-server: major
roder-core: major
roder-api: minor
roder-evals: patch
roder-ext-jsonl-thread-store: patch
roder-dist-hosted: patch
roder: patch
---

# Reduce memory and background activity in Roder Flash

Flash and its persistent daemon share event payloads across readers and reserve less memory for idle threads. Idle tabs wake on input and server activity. Streaming still saves every event, while the searchable history index catches up in batches and before reads.

Rust callers that name the event subscription type should use `roder_api::events::EventReceiver`. Its `recv` and `try_recv` methods return owned envelopes. Read-only consumers can use `recv_shared`. The native window input sender now uses Tokio's unbounded channel. The app-server wire format is unchanged.
