---
roder: minor
roder-api: minor
roder-core: minor
roder-ext-anthropic: patch
roder-ext-claude-code: patch
roder-ext-inference-router: minor
---

# Add Claude Fable 5.2, task-aware Auto frontier routing, and provider fallback reliability fixes

- Add `claude-fable-5-2` (`anthropic`, `claude-code`) and `anthropic/claude-fable-5.2` (`openrouter`) to the model catalog, downgrade forced `tool_choice` to `auto` for Fable 5.2 in `roder-ext-anthropic`, and default `auto` baselines to `claude-fable-5-2` / `gpt-6.2-astra`.
- Add general-purpose task-domain affinity in `roder-ext-inference-router` (`general_engineering`, `scientific_and_mathematical`, `visual_and_spatial`, `cryptanalysis_and_low_level_security`) to select the strongest authenticated frontier model (`claude-fable-5-2` vs `gpt-6.2-astra`) for each workload.
- Raise the Claude Code CLI JSON stdout buffer ceiling to 64 MiB in `roder-ext-claude-code` so large tool responses and diffs never fail decoding at 1 MiB.
- Exclude an entire provider (rather than only a single model) on authentication/OAuth-expiry failures in `roder-core`, and append a continuation handoff message on mid-turn refusal/safety-interruption fallback so the fallback model completes the task end-to-end.
