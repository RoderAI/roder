---
roder-core: patch
---

# Truncation and prune notices state facts and keep the tail

- Truncation markers now report only what was cut, for example `[tool output truncated: 1022 lines total; lines 81-902 omitted]` or `[tool output truncated: 21090 chars omitted]`, with exact counts. They no longer tell the model to rerun the tool.
- Outputs over 200 lines keep the first 80 and the last 120 lines instead of the first 200, so trailing build and test errors stay visible.
- Spilled (artifact-backed) outputs carry a smaller, tail-biased inline excerpt: about 700 head characters and 2,000 tail characters (down from 6,000 in total), cut at line boundaries. When a tool already cut its text below that budget (a small explicit `max_output_tokens`), the excerpt is that cut text, so the model never sees more output than it asked for.
- Pruned tool outputs are replaced by a factual line such as `[tool output pruned from context: exec_command; 150000 bytes, 30000 lines]`.
