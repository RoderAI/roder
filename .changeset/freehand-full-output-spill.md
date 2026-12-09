---
roder-api: minor
roder-tools: minor
roder-core: patch
---

# Spilled exec output keeps the whole output in its artifact

- `roder-api` adds `TOOL_RESULT_FULL_TEXT_KEY` (`"full_text"`): a tool that cuts its result text for the model can put the complete text in `ToolResult::data` under this key.
- `exec_command`, `write_stdin` and `unified_exec` (local and remote runner) set it whenever their output was cut to the `max_output_tokens` tail. It holds everything captured, up to the 1 MiB capture buffer. If the buffer itself dropped output, the full text starts with a line such as `[240319 bytes omitted: the capture buffer keeps the last 1048576 bytes]`, and the model-visible `[N bytes omitted]` count now includes those bytes. The model-visible text and `aggregated_output` are still the truncated tail.
- The runtime removes the key from `data`. When a result spills to a context artifact, the spill decision, the artifact bytes and the inline excerpt use the full text, so `read_artifact` and `grep_artifact` can reach the start of a long command's output (before this, the artifact held only the last 24 KB).
