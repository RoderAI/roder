---
roder-core: minor
---

# Compaction triggers on the provider's reported input tokens

The compaction threshold was checked against an estimate of four characters per token for the transcript alone. Digit- and JSON-heavy tool output tokenizes at about two characters per token, and the estimate left out the instructions and tool schemas, so compaction ran late: with a 16,384-token window (threshold 14,745) the first compaction came after a 34,614-token request.

- **Calibrated estimate.** When a sampling request reports usage, its prompt tokens become the size of that request. The next check adds the estimated change in the transcript since then, scaled by what the last growth step cost in reported tokens per estimated token (between 1 and 4). In the same capture the first compaction now comes after a 13,570-token request, the largest request in 24 rounds falls from 34,614 to 13,888 tokens, and total input falls from 469,909 to 236,647 tokens.
- **Same units everywhere in the check.** The hysteresis after a compaction and the budget for the rounds kept verbatim (a quarter of the threshold) are measured in the same calibrated tokens. `ContextCompactionStarted`, `ContextCompactionRecorded` and `ContextCompactionSkipped` report calibrated estimates.
- **Fallback.** A thread with no reported usage keeps the four-characters-per-token estimate, so the offline fake provider and a resumed thread's first request behave as before. The estimate is taken when a response completes and applies only to the provider and model it was measured from. A response in which any usage event has `context_tokens` set (a provider that runs its own agent loop, such as Claude Code) is ignored, because its prompt tokens cover several requests. The Chat Completions prompt budget for custom providers still uses the plain estimate.
- **Threshold meaning.** `auto_compact_token_limit` and a custom provider's window threshold are now compared with the size of the whole request wherever the provider reports usage. A limit tuned for the old transcript-only estimate should be raised by the size of the instructions and tool schemas.
- **Nothing to compact.** When the instructions and tool schemas are over the threshold on their own and the transcript accounts for less than 5K reported tokens, the check skips instead of summarizing a near-empty transcript after the first response. With a 5,000-token window, 16 rounds make 3 summary requests instead of 5.
