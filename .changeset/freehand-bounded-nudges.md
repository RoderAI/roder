---
roder-core: minor
roder-config: patch
roder: patch
---

# Cap and bound the verification gate and tool-failure nudges

- The eval verification gate now prompts at most twice per turn; after that an unverified final answer is no longer blocked (the eval profile's single empty-tool-call nudge may still apply once) and the turn can end. Each prompt says which one it is (`prompt 1 of 2 this turn`) and no longer grows with the turn: changed files and open gaps list the first 10 and count the rest, tool evidence is a count per tool plus the latest 3 calls, tests run is a count plus the latest 2, and the original task is quoted up to 1,000 characters. Over a scripted 200-call eval turn the injected gate text falls from 20 prompts and 150,786 tokens to 2 prompts and 828 tokens (o200k).
- A consecutive tool-failure streak that continues the turn now gets one factual notice, such as `[tool failures] The last 5 tool calls failed. 5 of 128 allowed tool failures used this turn.`, instead of the prescriptive continuation prompt every 5 failures. Later failures in the same streak add nothing until a tool call succeeds. A 100-failure interactive turn now carries 1 notice (24 tokens) instead of 20 prompts (1,080 tokens). The per-turn failure ceiling still stops the turn.
- `[reliability] continue_on_failure_limit` now applies to interactive turns too: set it to `false` to stop an interactive turn at the consecutive-failure limit. Unset, interactive and eval turns continue and non-interactive turns stop, as before. `RuntimeReliabilityConfig::continue_on_failure_limit` is now an `Option<bool>`; use `continues_on_failure_limit(interactive)` for the effective value.
