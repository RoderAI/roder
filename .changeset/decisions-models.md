---
roder-ext-decisions: minor
roder-api: minor
roder-extension-host: minor
roder-configure: patch
roder: minor
---

# Ask decisions models

The new `decisions` extension asks models that answer a typed question with one of the offered options
and its probability instead of text. It works with every model on OpenRouter's Decisions API, such as
Cloudflare Clef, Google Gemini Decision, Parallel Decisions and TypeSafe Jev, and uses your OpenRouter
key.

Extensions can register such a provider with `ExtensionRegistryBuilder::decision_provider`. A question
that the model refused or left out is reported as unanswered, and a request can demand endpoints that
keep nothing of it.
