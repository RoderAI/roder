---
roder: major
roder-app-server: patch
roder-config: major
roder-configure: major
roder-core: patch
roder-dist-hosted: patch
roder-evals: major
roder-ext-anthropic: patch
roder-ext-bedrock: patch
roder-ext-claude-code: patch
roder-ext-cua: patch
roder-ext-deepseek: patch
roder-ext-hopper: patch
roder-ext-jev: patch
roder-ext-kimi-code: patch
roder-ext-openai-chat-completions: patch
roder-ext-opencode: patch
roder-ext-runner-sprites: patch
roder-ext-synthetic: patch
roder-ext-vertex: patch
roder-ext-webwright: patch
roder-ext-xiaomi-mimo: patch
roder-extension-host: major
roder-tui: patch
---

# Remove the experimental Zerolang integration

Roder no longer ships the `roder zerolang` command, `zerolang_*` tools,
`zerolang` Cargo feature, or `zero-coder-edits` distribution profile. The
standalone Zero compiler and existing project files are unchanged.
