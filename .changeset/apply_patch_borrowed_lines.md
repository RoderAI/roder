---
roder: patch
roder-edit-core: patch
roder-tools: patch
---

# Speed up apply_patch on large files and patches

Match against borrowed lines, copy unchanged spans directly to the result, and avoid allocating temporary strings for Unicode punctuation matching. Parse complete patch payloads without buffering lines or cloning streaming previews. Patch matching and line-ending behavior are unchanged.

Build only the diff rows shown by the tool, while retaining full rollback patches. Avoid constructing throwaway file contents during preflight, copying file contents in successful moves, and redundant filesystem lookups during path validation.
