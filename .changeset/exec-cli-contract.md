---
roder: minor
roder-api: minor
roder-core: minor
roder-ext-openai-responses: minor
---

`roder exec` now rejects unknown options, accepts `--effort`, `--service-tier` and `--verbosity`, adds piped input to a prompt given as an argument, and stops cleanly on SIGTERM or when its output is closed. `exec resume` honors `--model`, and `resume --last` stays in the current directory unless `--all` is given.
