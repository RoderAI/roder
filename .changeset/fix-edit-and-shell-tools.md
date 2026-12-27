---
roder: patch
roder-core: patch
roder-tools: patch
roder-ext-memory: patch
roder-gpui: patch
---

# Let edits delete text, and keep output when a command times out

- `edit` and `multi_edit` accept an empty `new_string`, so agents can delete text. `write_file` can write
  an empty file, and other tools can take blank values. Roder used to reject these calls before they ran.
- When a local shell command times out, the agent now sees what it printed before the timeout.
- `roder exec` no longer sometimes crashes at the end of a run when its output has been closed.
