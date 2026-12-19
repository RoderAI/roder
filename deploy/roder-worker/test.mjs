import { Miniflare } from "miniflare";
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm, readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const input = {
  model: { provider: "mock", model: "test" },
  prompt: "Find a seat",
  tools: [
    { name: "seat", description: "Get a seat", parameters: { type: "object" } },
  ],
};
const done = { Completed: { stop_reason: "stop" } };
const call = { id: "one", name: "seat", arguments: "{}" };

async function runtime(t, execute) {
  const dir = await mkdtemp(join(tmpdir(), "roder-worker-"));
  let mf;
  t.after(async () => {
    await mf?.dispose();
    await rm(dir, { recursive: true, force: true });
  });
  return async () => {
    await mf?.dispose();
    const script = await readFile(".wrangler/dist/index.js", "utf8");
    const wasm = script.match(/"\.\/([^"]+\.wasm)"/)[1];
    mf = new Miniflare({
      resourcePersistencePath: dir,
      workers: [
        {
          config: {
            name: "roder",
            compatibilityDate: "2026-10-01",
            manifest: {
              mainModule: "index.js",
              modules: {
                "index.js": { type: "esm", contents: script },
                [wasm]: {
                  type: "wasm",
                  contents: await readFile(".wrangler/dist/" + wasm),
                },
              },
            },
            env: {
              RUNS: {
                type: "durable-object",
                worker: "roder",
                exportName: "RoderRun",
              },
              ...(execute
                ? { EFFECTS: { type: "fetcher", handler: execute } }
                : { AI: { type: "worker", worker: "mock" } }),
            },
            exports: {
              RoderRun: { type: "durable-object", storage: "sqlite" },
            },
          },
        },
        {
          config: {
            name: "mock",
            compatibilityDate: "2026-10-01",
            manifest: {
              mainModule: "mock.js",
              modules: {
                "mock.js": {
                  type: "esm",
                  contents: `
          import {WorkerEntrypoint} from "cloudflare:workers";
          export default class Mock extends WorkerEntrypoint {
            async run(model, {messages}) {
              return {response:model+" "+messages[0].content,usage:{prompt_tokens:2,completion_tokens:3,total_tokens:5}};
            }
          }
        `,
                },
              },
            },
          },
        },
      ],
    });
    return mf.getWorker();
  };
}

async function until(worker, check, tenant = "tenant") {
  for (let n = 0; n < 200; n++) {
    const status = await worker.status(tenant, "run");
    if (check(status)) return status;
    await delay(50);
  }
  assert.fail(
    "Run stalled: " + JSON.stringify(await worker.status("tenant", "run")),
  );
}

test("restarts mid-turn and retries an effect with the same key", async (t) => {
  const calls = [];
  const boot = await runtime(t, async (req) => {
    calls.push({
      key: req.headers.get("idempotency-key"),
      run: JSON.parse(decodeURIComponent(req.headers.get("roder-run"))),
      effect: await req.json(),
    });
    switch (calls.length) {
      case 1:
        return Response.json({
          inference: [{ ToolCallCompleted: call }, done],
        });
      case 2:
        return new Response(null, { status: 503 });
      case 3:
        return Response.json({
          tool: { id: "one", result: "A4", is_error: false },
        });
      default:
        return Response.json({
          inference: [{ MessageDelta: { text: "Seat A4" } }, done],
        });
    }
  });
  let worker = await boot();
  await worker.start("tenant", "run", input);
  await until(
    worker,
    (s) => s.revision === 1 && s.attempts === 1 && calls.length === 2,
  );
  worker = await boot();
  const result = await until(worker, (s) => s.outcome);
  assert.equal(result.revision, 3);
  assert.equal(result.outcome.Completed.text, "Seat A4");
  assert.equal(calls.length, 4);
  assert.deepEqual(calls[1].run, ["tenant", "run"]);
  assert.deepEqual(calls[1].effect, { Tool: call });
  assert.deepEqual(calls[1], calls[2]);
  assert.notEqual(calls[0].key, calls[1].key);
  assert.equal(calls[3].effect.Infer.transcript.at(-1).ToolResult.result, "A4");
  assert.equal(await worker.status("other", "run"), null);
  await assert.rejects(
    async () => worker.start("tenant", "run", input),
    /Run already exists/,
  );
  const resumed = await (await boot()).status("tenant", "run");
  assert.equal(resumed.revision, 3);
  assert.equal(resumed.outcome.Completed.text, "Seat A4");
});

test("rejects unoffered tools and invalid input without dispatching tools", async (t) => {
  let requests = 0;
  const boot = await runtime(t, async () => {
    requests++;
    return Response.json({
      inference: [{ ToolCallCompleted: { ...call, name: "unoffered" } }, done],
    });
  });
  const worker = await boot();
  await assert.rejects(
    async () => worker.start("tenant", "run", { ...input, prompt: " " }),
    /empty prompt/,
  );
  assert.equal(await worker.status("tenant", "run"), null);
  await worker.start("tenant", "run", input);
  const result = await until(worker, (s) => s.outcome);
  assert.match(result.outcome.Failed, /Invalid/);
  assert.equal(requests, 1);
  assert.equal(result.revision, 1);
});

test("Workers AI text generation persists usage and isolates tenant keys", async (t) => {
  const boot = await runtime(t);
  const worker = await boot();
  const text = {
    model: { provider: "workers-ai", model: "demo" },
    prompt: "Hello",
  };
  await assert.rejects(
    async () => worker.start("tenant", "run", input),
    /EFFECTS/,
  );
  await Promise.all([
    worker.start("tenant", "run", text),
    worker.start("other", "run", { ...text, prompt: "Elsewhere" }),
  ]);
  const status = await until(worker, (s) => s.outcome);
  assert.equal(status.outcome.Completed.text, "demo Hello");
  assert.equal(status.usage[0].total_tokens, 5);
  const other = await until(worker, (s) => s.outcome, "other");
  assert.equal(other.outcome.Completed.text, "demo Elsewhere");
});
