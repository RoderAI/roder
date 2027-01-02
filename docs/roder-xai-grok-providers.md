# Roder xAI Grok Providers

Roder exposes Grok models through two provider ids:

- `xai`: direct xAI API-key auth with `XAI_API_KEY`.
- `supergrok`, shown as Grok Build: sign in to an xAI account with `roder auth login supergrok`.

Both providers use `provider/model` labels such as `xai/grok-4.7` and `supergrok/grok-4.7`. `supergrok` lists the curated catalog in `crates/roder-api/src/catalog/xai.rs`; it does not query xAI for models.

## Direct xAI API Key

Set an API key in the environment:

```sh
export XAI_API_KEY=...
roder --provider xai/grok-4.7
```

`RODER_XAI_API_KEY` is also accepted. The xAI base URL defaults to `https://api.x.ai/v1` and can be overridden with `RODER_XAI_BASE_URL` or `XAI_BASE_URL` for compatible test endpoints.

You can also store the API key in config:

```toml
[providers.xai]
api_key = "..."
```

## Grok Build Sign-In

Roder shows this provider as **Grok Build**. Its id is `supergrok`, which is what model names, config and `auth/supergrok/*` methods use; `grok-build` is accepted wherever a provider id is typed.

```sh
roder auth login supergrok
roder auth status supergrok
roder auth logout supergrok
```

Sign in with any xAI account; what you can use depends on its plan, such as SuperGrok or X Premium+. The provider menu (`Ctrl+P`) starts the same sign-in. It uses the OAuth 2.0 device flow: approve the code in the browser that opens.

Roder keeps the sign-in in `$HOME/.roder/auth/supergrok.json`, readable only by you, and refreshes it automatically. A lock file beside it keeps several Roder processes from spending the same refresh token. If xAI rejects a token early, Roder refreshes it and retries the request once.

### Using the Grok Build CLI's sign-in

Without its own sign-in, Roder uses the one in the Grok Build CLI's `~/.grok/auth.json` (or wherever `GROK_AUTH_PATH` or `GROK_HOME` points). `roder auth status supergrok` says when it does.

- Roder only reads that file. It never refreshes the session, because that would sign Grok Build out. When it expires, open `grok` to renew it.
- Only sessions issued by xAI work. If you signed in to Grok Build through Cursor or your company's identity provider, run `roder auth login supergrok` instead.
- `roder auth logout supergrok` forgets Roder's own sign-in only. Run `grok logout` to remove the other.

## Models

Current visible Grok entries:

- `grok-4.7`: 500,000 token context, default high reasoning (low/medium/high/xhigh). Default for both providers.
- `grok-4.6`: 500,000 token context, default high reasoning (low/medium/high/xhigh).
- `grok-4.3`: 1,000,000 token context. Hidden on `supergrok`.
- `grok-composer-2.5-fast`: 200,000 token context coding model on `supergrok` (no image inputs).
- `grok-4.20-multi-agent-0309`: 2,000,000 token context, 1,800,000 token auto-compaction threshold.
- `grok-4.20-0309-reasoning`: 2,000,000 token context, 1,800,000 token auto-compaction threshold.
- `grok-4.20-0309-non-reasoning`: 2,000,000 token context, 1,800,000 token auto-compaction threshold.

The `grok-4.20-*` models are hidden on `supergrok`.

Roder intentionally does not list retired Grok models such as `grok-3` or `grok-code-fast-1`.

## Request Shape

For xAI-compatible Responses requests, Roder:

- Sends `x-grok-conv-id` from the thread id.
- Sends body-level `prompt_cache_key` from the thread id.
- Omits `reasoning.encrypted_content` for both providers.
- Sends `reasoning.effort` only for models whose catalog entry lists configurable reasoning efforts.

xAI answers a rejected sign-in token with 403 and the code `unauthenticated:bad-credentials`. Other 403 errors concern the plan or quota and are reported with the original error text.

## Live Tests

Normal tests do not require xAI network access. Live checks must be explicitly opted into with `RODER_XAI_LIVE=1` and a valid xAI API key or Grok Build sign-in:

```sh
RODER_XAI_LIVE=1 cargo test -p roder-ext-xai --test live_xai -- --ignored --nocapture
```

The test sends a text turn at low and xhigh effort and a tool call to `grok-4.7`. It uses `supergrok` when signed in, and the xAI API when `XAI_API_KEY` is set.
