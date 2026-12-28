---
roder: patch
roder-tui: patch
roder-extension-host: patch
roder-ext-openai-responses: patch
roder-ext-opencode: patch
roder-ext-cursor: patch
roder-ext-synthetic: patch
roder-ext-roder-cloud: patch
roder-ext-xai: patch
---

# Open the model menu instantly

Ctrl+P opens at once instead of waiting for every provider. Model lists come from `models-cache.json` and refresh in the background when they are stale, including Roder Cloud and custom providers, which used to fetch on every open. Listing models no longer tries to renew an expired SuperGrok sign-in. A failed refresh waits a minute before trying again, and providers no longer overwrite each other's cached lists.
