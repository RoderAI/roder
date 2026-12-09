---
roder-ext-openai-responses: patch
---

# Codex WebSocket requests keep the turn's sticky route

The Codex backend sends an `x-codex-turn-state` token in a `codex.response.metadata` event. Roder only looked for it in the WebSocket handshake response, where the backend does not send it, so the token never went back. Now the turn's first token is sent back in `client_metadata` on every later `response.create` of the same turn, and as a header when a socket reconnects inside the turn, and it is dropped when a new turn starts. This matches the Codex CLI's client/server contract.

`RODER_RESPONSES_WIRE_LOG=/path/file.jsonl` appends the Responses request bodies and non-delta events to a JSONL file for prompt-cache diagnostics. A new log file is created readable by its owner only (mode 0600). Transport headers are never written, and the routing token is redacted.
