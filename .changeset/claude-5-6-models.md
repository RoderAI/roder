---
roder-api: minor
roder-core: patch
roder-ext-anthropic: patch
roder-ext-inference-router: patch
roder: minor
---

# Add Claude Opus 5.6 and Claude Sonnet 5.6

Claude Opus 5.6 and Claude Sonnet 5.6 are available through Anthropic, Claude Code, and OpenRouter. Auto routing and model fallback prefer them over their 5.5 versions. Direct Anthropic requests to Sonnet 5.5 and the 5.6 models no longer send the forced tool choice that those models reject.
