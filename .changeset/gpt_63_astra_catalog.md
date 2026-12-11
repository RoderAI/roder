---
roder-api: patch
roder-app-server: patch
roder-core: patch
roder-ext-codex-backend: patch
roder-ext-openai-responses: patch
roder-tui: patch
roder: patch
---

# Replace older Astra entries with GPT-6.3 Astra

Offer GPT-6.3 Astra in the built-in OpenAI, Codex, and OpenRouter model
catalogs in place of older Astra entries. Keep retired Astra routes out of
discovered and cached model lists. New CLI setups using OpenAI or Codex also
select GPT-6.3 Astra.
