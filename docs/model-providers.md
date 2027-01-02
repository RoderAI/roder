# Model providers

Roder model references use canonical `<backend>/<provider>/<model_id>` format,
for example `roder/openai/gpt-6-sol`, `roder/synthetic/syn:large:text`,
`codex/openai/gpt-6.3-astra`, `claude-code/anthropic/sonnet`, or
`pi/anthropic/claude-sonnet-4-5`. Select a model from the TUI picker (`Ctrl+P`),
switch live or across backends with `/model <backend>/<provider>/<model_id>` or
`/backend`, launch directly with `roder --model <backend>/<provider>/<model_id>`,
or set defaults in `~/.roder/config.toml`:

```toml
model = "roder/synthetic/syn:large:text"

[providers.synthetic]
api_key_env = "SYNTHETIC_API_KEY"
base_url = "https://api.synthetic.new/openai/v1"
```

Quickstart for bundled native (`roder`) chat providers:

| Provider | Setup | Example model |
| --- | --- | --- |
| OpenAI | `export OPENAI_API_KEY=...` | `roder/openai/gpt-6-sol` |
| Codex | `roder auth login codex` | `roder/codex/gpt-6-sol` |
| Anthropic | `export ANTHROPIC_API_KEY=...` | `roder/anthropic/claude-sonnet-4-6` |
| Gemini | `export GEMINI_API_KEY=...` | `roder/gemini/gemini-helium` |
| Vertex AI | `export GOOGLE_APPLICATION_CREDENTIALS=/path/to/service-account.json` | `roder/vertex/gemini-helium` |
| xAI | `export XAI_API_KEY=...` | `roder/xai/grok-4.5` |
| Grok Build (SuperGrok) | `roder auth login supergrok` | `roder/supergrok/grok-4.7` |
| OpenCode Zen | `export OPENCODE_API_KEY=...` | `roder/opencode/gpt-6-sol` |
| OpenCode Go | `export OPENCODE_GO_API_KEY=...` | `roder/opencode-go/kimi-k2.6` |
| OpenRouter | `export OPENROUTER_API_KEY=...` | `roder/openrouter/x-ai/grok-build-0.1` |
| Fireworks AI | `export FIREWORKS_API_KEY=...` | `roder/fireworks/accounts/fireworks/models/qwen3-235b-a22b` |
| Cursor | `export CURSOR_API_KEY=...` | `roder/cursor/composer-2.5` |
| Claude Code | `export RODER_CLAUDE_CODE_CLI_PATH=claude` | `roder/claude-code/sonnet` |
| Kimi Code | `roder auth login kimi-code` or `export KIMI_CODE_API_KEY=...` | `roder/kimi-code/kimi-for-coding` |
| Xiaomi MiMo | `export MIMO_API_KEY=...` | `roder/xiaomi-mimo/mimo-v2.5-pro` |
| Xiaomi MiMo Token Plan | `export MIMO_TOKEN_PLAN_API_KEY=tp-...` | `roder/xiaomi-mimo-token-plan/mimo-v2.5-pro` |
| Roder Cloud | `roder auth login roder-cloud` or `export RODER_CLOUD_API_KEY=...` | `roder/roder-cloud/<model-id>`, listed by `/model` after signing in |
| Synthetic | `export SYNTHETIC_API_KEY=...` | `roder/synthetic/syn:large:text` |
| DeepSeek Platform | `export DEEPSEEK_API_KEY=...` | `roder/deepseek/deepseek-flash` |
| Hopper | `export HOPPER_API_KEY=...` | `roder/hopper/deepseek-v4.1-flash-1017` |

Useful commands:

```sh
roder auth status
roder providers list
roder app-server --listen 127.0.0.1:0
```

The Codex OAuth picker includes GPT-5.6 Sol, Terra, and Luna alongside GPT-5.5,
GPT-5.4, GPT-5.4 Mini, and GPT-5.3 Codex Spark. Sol and Terra support reasoning
efforts through Ultra; Luna supports efforts through Max. Ultra keeps the
selected mode visible in Roder, sends the model's `max` wire effort, and enables
proactive multi-agent delegation, which can increase subscription usage. The same
proactive multi-agent policy is also available as a first-class **Ultra mode**
for any model via `/ultra` (app-server: `thread/set_ultra_mode`); see
[`docs/ultra-mode.md`](./ultra-mode.md). Model availability still depends
on the signed-in Codex account.

Media and speech providers use their own commands:

```sh
roder media providers
roder media generate "a tiny blue dot" --provider openai --model gpt-image-2.6-flare --size 1024x1024
roder media generate "a product hero image" --provider google --model gemini-nano-banana-3
roder speech synthesize "Hello from MiMo" --provider xiaomi-mimo --model mimo-v2.5-tts --voice Chloe --output hello.wav
```

Detailed provider docs live in [`docs/roder-opencode-providers.md`](./roder-opencode-providers.md),
[`docs/roder-openrouter-provider.md`](./roder-openrouter-provider.md),
[`docs/roder-xai-grok-providers.md`](./roder-xai-grok-providers.md),
[`docs/roder-kimi-code-provider.md`](./roder-kimi-code-provider.md),
[`docs/roder-xiaomi-mimo-providers.md`](./roder-xiaomi-mimo-providers.md),
[`docs/roder-synthetic-provider.md`](./roder-synthetic-provider.md),
[`docs/roder-deepseek-provider.md`](./roder-deepseek-provider.md),
[`docs/roder-hopper-provider.md`](./roder-hopper-provider.md), and
[`docs/roder-image-generation-providers.md`](./roder-image-generation-providers.md).
