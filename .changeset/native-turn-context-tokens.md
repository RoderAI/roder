---
roder-core: patch
roder: patch
---

# Report the context window size on native turn usage

Turn usage sums every model request in a turn, so clients sizing the context window from it
overcounted by the number of requests. The runtime now stamps each turn's usage with
`context_tokens`: the latest request's prompt plus output (or the summary size after native
compaction). Provider-reported `context_tokens`, such as Claude Code's, still take precedence.
