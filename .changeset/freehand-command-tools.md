---
roder-tools: minor
---

# Command tools return when the process exits and report timeouts

`exec_command`, `write_stdin` and `unified_exec` now return as soon as the command exits instead of sleeping for the whole `yield_time_ms`/`timeout_ms`; the schema text says so and states the 1000 ms default. `unified_exec` can poll a running session with empty `input`. The `shell` tool returns when its process exits (not when its pipes close), so `cmd &` no longer blocks until the timeout and its background job survives; on timeout it keeps the output captured so far, and its text gains a `Timeout:` line when the call timed out or its timeout was clamped or shortened by the turn deadline. Timed-out `exec_command` results also state the timeout.
