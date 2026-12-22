---
roder: patch
roder-ext-openai-responses: patch
---

Turning reasoning off now works for OpenAI and Codex models that support it. Roder left the setting out of the request, so models such as GPT-6 Luna used their own default effort instead.
