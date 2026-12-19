import { DurableObject, WorkerEntrypoint } from "cloudflare:workers";
import { RunStore } from "./store";

interface Env {
  RUNS: DurableObjectNamespace<RoderRun>;
  AI: Ai;
  EFFECTS?: Fetcher;
}

type Input = {
  prompt: string;
  model: { provider: string; model: string };
  tools?: { name: string; description: string; parameters: unknown }[];
};

// Only trusted Workers with a service binding can submit work.
export default class Roder extends WorkerEntrypoint<Env> {
  #run(tenant: string, id: string) {
    for (const key of [tenant, id]) {
      if (typeof key !== "string" || !key.trim() || key.length > 128)
        throw new Error("Invalid run key");
    }
    return this.env.RUNS.getByName(JSON.stringify([tenant, id]));
  }

  async start(tenant: string, id: string, input: Input) {
    return this.#run(tenant, id).start(input);
  }

  async status(tenant: string, id: string) {
    return this.#run(tenant, id).status();
  }
}

export class RoderRun extends DurableObject<Env> {
  readonly #store = new RunStore(this.ctx.storage);

  status() {
    const run = this.#store.current();
    if (!run) return null;
    return {
      usage: this.#store.usage(),
      revision: run.revision,
      attempts: run.attempts,
      outcome: run.outcome ? JSON.parse(run.outcome) : null,
    };
  }

  async start(input: Input) {
    if (this.#store.current()) throw new Error("Run already exists");
    if (
      !this.env.EFFECTS &&
      (input.tools?.length || input.model.provider !== "workers-ai")
    ) {
      throw new Error("Custom providers and tools require an EFFECTS binding");
    }
    this.#store.create(JSON.stringify(input));
    await this.ctx.storage.setAlarm(Date.now());
    return this.status();
  }

  async alarm() {
    const run = this.#store.current();
    if (!run || run.outcome) return;
    // Persist a wakeup before dispatch. A crash can repeat the same operation.
    if (run.attempts >= 4) {
      this.#store.complete(
        run,
        JSON.stringify({ failed: "Effect retry limit reached" }),
      );
      return;
    }
    this.#store.reserve();
    await this.ctx.storage.setAlarm(Date.now() + 60_000);
    let event: string;
    try {
      event = await this.#execute(this.#store.effect(run), run.revision);
    } catch {
      await this.ctx.storage.setAlarm(Date.now() + 2000 * 2 ** run.attempts);
      return;
    }
    if (this.#store.complete(run, event)) await this.ctx.storage.deleteAlarm();
    else await this.ctx.storage.setAlarm(Date.now());
  }

  async #execute(effect: ReturnType<RunStore["effect"]>, revision: number) {
    if (this.env.EFFECTS) {
      const response = await this.env.EFFECTS.fetch(
        "https://effects.internal/execute",
        {
          method: "POST",
          headers: {
            "content-type": "application/json",
            "roder-run": encodeURIComponent(this.ctx.id.name!),
            "idempotency-key": this.ctx.id.toString() + ":" + revision,
          },
          body: JSON.stringify(effect),
          signal: AbortSignal.timeout(50_000),
        },
      );
      if (!response.ok) throw new Error("Dispatch failed");
      const decoder = new TextDecoder();
      let result = "",
        size = 0;
      if (response.body) {
        for await (const chunk of response.body) {
          size += chunk.length;
          if (size > 512 * 1024)
            return JSON.stringify({ failed: "Effect response too large" });
          result += decoder.decode(chunk, { stream: true });
        }
      }
      return result + decoder.decode();
    }

    const request = effect.Infer;
    if (
      !request ||
      request.tools.length ||
      request.model.provider !== "workers-ai"
    ) {
      return JSON.stringify({ failed: "Missing EFFECTS binding" });
    }
    const output: unknown = await this.env.AI.run(request.model.model, {
      messages: [
        { role: "user", content: request.transcript[0].UserMessage.text },
      ],
    });
    if (!isText(output))
      return JSON.stringify({ failed: "Expected text generation" });
    return JSON.stringify({
      inference: [
        { MessageDelta: { text: output.response } },
        ...(output.usage ? [{ Usage: output.usage }] : []),
        { Completed: { stop_reason: "stop" } },
      ],
    });
  }
}

function isText(output: unknown): output is AiTextGenerationOutput {
  return (
    !!output &&
    typeof output === "object" &&
    "response" in output &&
    typeof output.response === "string"
  );
}
