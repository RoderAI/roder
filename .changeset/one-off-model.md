---
roder: patch
roder-tui: patch
---

`--model` no longer changes your default model. `roder exec` never writes your config, and stops with an error when the `--model` provider is unknown or has no credentials instead of running another model. In a TUI started with `--model`, changing the model or effort applies to that session only.
