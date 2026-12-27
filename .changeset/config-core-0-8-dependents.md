---
roder-app-client: patch
roder-app-server: patch
roder-dist-hosted: patch
roder-durable-worker: patch
roder-evals: patch
roder-ext-anthropic: patch
roder-ext-bedrock: patch
roder-ext-cua: patch
roder-ext-jev: patch
roder-ext-openai-chat-completions: patch
roder-ext-opencode: patch
roder-ext-webwright: patch
roder-extension-host: patch
roder-gpui: patch
---

# Move to roder-config and roder-core 0.8

These releases use the 0.8 config and core crates, which drop the "workflow" trigger word. In Flash, prompts that mention "workflow" are sent normally; use `/workflow <task>` to plan one.
