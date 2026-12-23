# Roder Web Search

Roder uses OpenAI hosted web search by default. Hosted search is sent to the Responses API as a provider-native `web_search` tool, so it is not listed as a local `tools/list` executor.

Use `mode = "live"` to allow live internet access, or `mode = "disabled"` to turn hosted web search off:

```toml
[web_search]
mode = "live" # default is "cached", which uses cached hosted search
```

Set `RODER_WEB_SEARCH_MODE=live`, `cached`, `external`, or `disabled` to override this from the environment.

The TUI menu (`Ctrl+P`) exposes hosted web search choices under Settings: Cached hosted, Live hosted, and Disabled. See [Managing providers in the TUI](#managing-providers-in-the-tui) for external providers.

## Managing Providers In The TUI

The settings menu item "Web search provider" opens a submenu that lists both
surfaces in one place:

- **Hosted (OpenAI/Codex)**: Cached hosted, Live hosted, Disabled. Selecting one
  applies immediately and persists the hosted `mode`.
- **External providers**: the ones your build includes. The standard build has
  Firecrawl, Tavily, Perplexity and Parallel. Synthetic needs a build with the
  `synthetic-search` feature. Each row shows where its API key comes from (saved,
  or an environment variable such as `FIRECRAWL_API_KEY`), and a check marks the
  active one. Choose a provider to set its key or switch to it.

On a provider's screen, paste a key and press Enter. This saves it to
`[web_search.<provider>] api_key` in `~/.roder/config.toml` and makes that provider
active. Press `Ctrl+O`, or click "Get an API key", to open the page where that
provider creates keys. `Ctrl+O` also works on a highlighted row in the list. A
provider that already has a key offers "Use ... for web search".

You can also set the provider's environment variable (see [Environment](#environment))
instead of pasting a key. A saved key wins over the variable. When both exist, the
provider's screen offers to remove the saved key and use the variable.

Changes apply without a restart: the next model request in every thread, including
subagents, uses the new provider. Choosing a hosted mode or Disabled removes the
external search tools. A search that is already running finishes with the old provider.

Roder reads environment variables from the process that runs the app-server. A variable
you set later is not visible until that process restarts. With `roder --persistent`, that
is the background process, and Roder Flash opened from the Dock does not read your shell
profile. In those cases, paste the key instead.

The same hosted modes and external providers are also exposed in the `Ctrl+P`
menu under Settings (search for "web search"), each labelled with its
API key source. The list comes from the app-server, so it matches the build
that runs the search.

### Synthetic auto-setup

This applies to builds with the `synthetic-search` feature.

Synthetic web search shares `SYNTHETIC_API_KEY` with the Synthetic Chat
Completions provider. When you configure the `synthetic` inference provider and
paste its key (stored under `[providers.synthetic]`), the synthetic search
provider auto-configures: it reports its key as configured in the menu, its
`[web_search.synthetic]` sub-section is enabled, and it borrows that key at
runtime — you do not need to re-enter a key under `[web_search.synthetic]`.
Selecting Synthetic in the submenu then works right away.

## External Provider Router

Roder can also install web search through native extension crates. In this mode the canonical local tool is `web_search`; provider-specific tools are only exposed when `namespaced_tools = true`.

## Config

Add one provider to `~/.roder/config.toml`:

```toml
[web_search]
mode = "external"
provider = "tavily"
namespaced_tools = false
max_results = 8
timeout_seconds = 20

[web_search.tavily]
enabled = true
api_key_env = "TAVILY_API_KEY"
project_env = "TAVILY_PROJECT"
base_url = "https://api.tavily.com"
search_depth = "basic"
```

Supported provider values are `firecrawl`, `tavily`, `perplexity`, `parallel`, and `synthetic`. Explicit config values win over environment values; environment variables fill missing config values.

## Environment

- `FIRECRAWL_API_KEY`, `FIRECRAWL_BASE_URL`
- `TAVILY_API_KEY`, `TAVILY_PROJECT`, `TAVILY_BASE_URL`
- `PERPLEXITY_API_KEY`, `PERPLEXITY_BASE_URL`
- `PARALLEL_API_KEY`, `PARALLEL_BASE_URL`
- `SYNTHETIC_API_KEY`, `SYNTHETIC_BASE_URL`, `RODER_SYNTHETIC_BASE_URL`

## Provider Fit

- Firecrawl: web search with optional markdown page extraction through `include_content`.
- Tavily: fast structured search with answer and raw-content options.
- Perplexity: ranked search results; Sonar answer mode is intentionally deferred until bounded normalization is stable.
- Parallel: objective-oriented search with LLM-optimized excerpts.
- Synthetic: Synthetic's first-party `/v2/search` HTTP API; backed by the same `SYNTHETIC_API_KEY` already used for Synthetic Chat Completions, so existing Synthetic subscriptions work without an extra account.

## Local And Live Tests

Local tests do not require credentials:

```sh
cargo test -p roder-ext-firecrawl-search
cargo test -p roder-ext-tavily-search
cargo test -p roder-ext-perplexity-search
cargo test -p roder-ext-parallel-search
cargo test -p roder-ext-synthetic-search
cargo test -p roder-extension-host -p roder-app-server web_search
```

Live smoke tests are opt in:

```sh
RODER_LIVE_WEB_SEARCH=1 FIRECRAWL_API_KEY="$FIRECRAWL_API_KEY" cargo test -p roder-ext-firecrawl-search --test firecrawl_search -- --ignored
RODER_LIVE_WEB_SEARCH=1 TAVILY_API_KEY="$TAVILY_API_KEY" cargo test -p roder-ext-tavily-search --test live -- --ignored
RODER_LIVE_WEB_SEARCH=1 PERPLEXITY_API_KEY="$PERPLEXITY_API_KEY" cargo test -p roder-ext-perplexity-search --test live -- --ignored
RODER_LIVE_WEB_SEARCH=1 PARALLEL_API_KEY="$PARALLEL_API_KEY" cargo test -p roder-ext-parallel-search --test live -- --ignored
RODER_LIVE_WEB_SEARCH=1 SYNTHETIC_API_KEY="$SYNTHETIC_API_KEY" cargo test -p roder-ext-synthetic-search --test live -- --ignored
```

Tool specs, extension manifests, errors, and app-server discovery responses must not expose API keys or auth headers.
