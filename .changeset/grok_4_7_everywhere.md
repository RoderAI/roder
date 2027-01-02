---
roder: patch
roder-api: patch
roder-ext-cursor: patch
roder-ext-openai-responses: patch
roder-ext-openrouter: patch
roder-ext-xai: patch
---

# Use Grok 4.7 across providers and apply its reasoning effort

Grok 4.7 is now the default OpenRouter model and is in the built-in Cursor model list. xAI and SuperGrok now send the reasoning effort you choose for Grok 4.7; before, it was ignored. On OpenRouter, Grok 4.7 and 4.6 offer low, medium, high and xhigh effort, with high as the default.
