---
roder: minor
roder-api: minor
roder-app-server: minor
roder-commands: patch
roder-config: minor
roder-configure: patch
roder-core: minor
roder-ext-antigravity-backend: patch
roder-ext-browser-use: patch
roder-ext-claude-code: patch
roder-ext-claude-code-backend: patch
roder-ext-codex-backend: patch
roder-ext-cua: patch
roder-ext-jev: patch
roder-ext-pi-backend: patch
roder-ext-subagents: patch
roder-extension-host: patch
roder-gpui: patch
roder-protocol: minor
roder-sdk-python: minor
roder-sdk-typescript: minor
roder-tui: minor
---

Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.
