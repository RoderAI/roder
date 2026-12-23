---
roder: minor
roder-tui: minor
roder-app-server: minor
roder-protocol: minor
roder-config: minor
roder-extension-host: minor
roder-api: minor
roder-skills: patch
---

# Switch web search providers without a restart

Choosing Firecrawl, Tavily, Perplexity or Parallel in Settings > Web search provider now applies
right away, in open threads too. So does going back to hosted search or turning it off.

The menu also shows where each API key comes from: a saved key, or an environment variable such as
`FIRECRAWL_API_KEY`. You can switch from a saved key to the variable there.
