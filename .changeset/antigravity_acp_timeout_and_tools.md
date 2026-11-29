---
roder: patch
roder-ext-antigravity-backend: patch
roder-app-server: patch
---

# Fix Antigravity ACP turn/startup timeouts and tool event recording

- Remove the forced 600s turn deadline in `roder-ext-antigravity-backend`, keep a 30s cancellation deadline on `interrupt()`, and raise startup/control ACP RPC timeouts to 90s/60s.
- Emit `ToolStarted` before `ToolFinished` for single completed `tool_call` events, fall back to `args`/`name`/`rawOutput`, and backfill missing tool inputs in history.
- Mark threads idle and record turn failure details in `roder-app-server` when a backend event stream terminates with an error.
