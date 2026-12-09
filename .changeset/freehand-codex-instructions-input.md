---
roder-ext-openai-responses: minor
roder-ext-jev: patch
---

# Codex requests send instructions as the first input message

The Codex backend never serves the top-level `instructions` field from its prompt cache, so every model call paid for Roder's stable instructions again (896 tokens per call in the live runs). Codex requests now carry the same text as one leading `developer` input message and no `instructions` field, as the Codex CLI does. In live runs the median share of the previous request left uncached per call fell from 1,371 tokens to 91, against 85 for the Codex CLI on the same task. About a third of calls still reused only an older prefix, which the Codex CLI did not show, so the mean (1,397 against 90) is not closed. Other providers keep their instruction placement.

`ResponsesDialect::uses_top_level_instructions` is replaced by `ResponsesDialect::instructions_placement`, which returns an `InstructionsPlacement` (`TopLevel`, `DeveloperMessage` or `SystemMessages`) for a provider.

The window kept by native compaction no longer includes the leading instruction and per-turn context messages, for any provider, so a request after compaction sends each once.

The Jev text helper builds its Codex requests through the same mapping, so its instructions move to the leading developer message too. Native compaction requests use the same placement, so they share the turn requests' cached prefix.
