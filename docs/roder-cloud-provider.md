# Roder Cloud Provider

Run models on [roder.cloud](https://roder.cloud) and pay with Roder Cloud credit. The provider ID is `roder-cloud`.

## Sign in

```sh
roder auth login roder-cloud
roder auth status roder-cloud
roder auth logout roder-cloud
```

Your browser opens. Choose who pays, yourself or an organization you own or administer, and approve. Roder then saves an API key in its config and loads the models on sale. Over SSH, open the printed link on any device.

You can also sign in without leaving the app: `/auth roder-cloud` in the terminal, or **Sign in to Roder Cloud** under Accounts in Flash. Clients of the app-server call `auth/roder-cloud/login`, `auth/roder-cloud/status` and `auth/roder-cloud/logout`.

Signing out deletes the key from your account. A key you made by hand stays valid.

For scripts, create a key at <https://roder.cloud/inference> and set it in the environment. It is used before a saved one:

```sh
export RODER_CLOUD_API_KEY="roder_..."
```

## Models

The model list comes from the service, so Roder has no built-in names or default model. Choose one with `/model`, or:

```sh
roder exec --model roder/roder-cloud/<model-id> "..."
```

Some models also run faster at a higher price. Ask for that with `--service-tier fast` or `--service-tier ultrafast`.

Balance, prices and usage charts are at <https://roder.cloud/inference>.

## How it works

Turns go to `POST {base_url}/responses`, the OpenAI Responses API, streamed. Function tools, parallel calls, images and prompt caching work as they do with OpenAI. Reasoning efforts are offered for the models that accept them. Requests set `store` to false, so Roder Cloud keeps no copy of the conversation.

There is no hosted web search. Roder's own web search tools work.

| Setting | Meaning |
| --- | --- |
| `RODER_CLOUD_WEB_URL` | The site to sign in to. Defaults to `https://roder.cloud`. |
| `[providers.roder-cloud].base_url` or `RODER_CLOUD_BASE_URL` | API address including `/v1`. Defaults to `/v1` on that site. |

## Live check

This spends credit:

```sh
RODER_RODER_CLOUD_LIVE=1 RODER_CLOUD_API_KEY="roder_..." \
cargo test -p roder-ext-roder-cloud --test live_roder_cloud -- --ignored
```
