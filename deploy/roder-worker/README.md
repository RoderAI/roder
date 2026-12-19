# Roder for Cloudflare Workers

This private Worker runs one [durable Roder turn](../../crates/roder-durable/README.md)
per tenant and run ID. The Rust kernel runs inside workerd as WebAssembly.
It validates model events and tool results, enforces the tool allowlist and
round limit, and writes the same versioned Postcard checkpoints as native Roder.
The Worker supplies SQLite, alarms and inference. It needs no container,
filesystem, shell, extension host, Node compatibility flag or external database.

## Build and test

From this directory with the repository Rust toolchain and Node 26 installed, run

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked --version 0.2.129
npm ci
npm test
```

The CLI version must match wasm-bindgen in Cargo.lock. The test builds the
release Wasm, checks TypeScript, bundles with Wrangler and runs the bundle in
Miniflare. It uses local substitutes for Workers AI and the effects service,
restarts workerd with persisted SQLite, and makes no billable inference calls.

## Deploy and call

Run `npm run build` and then `npx wrangler deploy` in the intended Cloudflare
account. The first deployment creates the SQLite class. Public routes are
disabled. Add the following service binding to a trusted caller's Wrangler config.

```json
{ "services": [{ "binding": "RODER", "service": "roder-worker" }] }
```

Authenticate the user and derive the tenant on the caller. Each bound caller
can read or start runs for any tenant. Use a unique run ID for each turn.

```ts
const id = crypto.randomUUID();
await env.RODER.start(tenant, id, {
  model: { provider: "workers-ai", model: "@cf/meta/llama-3.1-8b-instruct" },
  prompt: "Write a two-line welcome for our theatre.",
});
// Read again later using the same tenant and id.
const status = await env.RODER.status(tenant, id);
```

Start rejects duplicate keys. After an ambiguous start, read status before
retrying. Unknown keys return null. Status includes the committed revision,
attempts for the current operation, usage per inference when reported, and
an outcome. A null outcome means work is pending. Terminal outcomes are
`{Completed:{text,reason}}` or `{Failed:message}`.

## Custom inference and tools

The default adapter accepts text-only Workers AI models returning a response
string. For tool turns or other providers, bind a private Worker as
`EFFECTS` on **roder-worker**. This replaces dispatch for all effects. Keep
credentials, provider policy and tool authorization in that service. Allow
only trusted tool definitions in start input. For example, add
`tools: [{ name: "seat", description: "Find a seat", parameters: { type: "object" } }]`.

The service receives POST /execute with the native JSON effect. The
`roder-run` header is a URI-encoded JSON pair of tenant and run ID.
Return a successful JSON response containing a native event.

| Request | Example response |
| --- | --- |
| `{"Infer": <AgentInferenceRequest>}` | `{"inference":[{"ToolCallCompleted":{"id":"one","name":"seat","arguments":"{}"}},{"Completed":{"stop_reason":"stop"}}]}` |
| `{"Tool":{"id":"one","name":"seat","arguments":"{}"}}` | `{"tool":{"id":"one","result":"A4","is_error":false}}` |
| Next inference with replayed transcript | `{"inference":[{"MessageDelta":{"text":"Seat A4"}},{"Completed":{"stop_reason":"stop"}}]}` |

Return `{"failed":"reason"}` for permanent failures. Transport errors and
non-success statuses retry up to four total attempts. Dispatch is at least
once. Deduplicate side effects by the **Idempotency-Key** header, which stays
stable across retries and restarts. Persist results and reconcile ambiguous
external writes before repeating them. A model call can also incur repeat charges.

## Storage and limits

Each alarm reserves one attempt and arms recovery before external I/O. The
object atomically updates the revision, checkpoint, next tool or outcome and
appends transcript deltas and usage. Only inference reads the full history.
Each input and result is limited to 512 KiB, with a 512 KiB checkpoint,
1 MiB transcript delta and 4 MiB cumulative request and delta budget.
The service fetch timeout is 50 seconds. The native Unix CPU meter is excluded.
Run data remains in SQLite after completion. Set a retention policy before
handling sensitive content and keep secrets out of prompts and tool results.
