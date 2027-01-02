// Evaluated before the workflow. Returns the engine's side of the bridge; the
// script only ever sees `host`.
((maxAgents) => {
  const { stringify, parse } = JSON;
  const { defineProperty, freeze, keys } = Object;
  const options = ["label", "readonly", "schema", "model"];
  const waiting = new Map();
  let calls = [];
  let next = 0;

  // A resumed run replays its recorded answers, so it has to take the same steps.
  const unrepeatable = (name) =>
    function () {
      throw new Error(
        `${name} is not available in a workflow: a resumed run must repeat the same steps. Pass the value in as an argument.`,
      );
    };
  Math.random = unrepeatable("Math.random()");
  freeze(Math);
  const date = freeze(Object.assign(unrepeatable("Date"), { now: unrepeatable("Date.now()") }));
  defineProperty(globalThis, "Date", { value: date, writable: false, configurable: false });

  const ignore = () => {};
  globalThis.console = freeze({ log: ignore, info: ignore, warn: ignore, error: ignore, debug: ignore });

  const agent = (prompt, given = {}) => {
    if (typeof prompt !== "string" || prompt.trim() === "") {
      throw new TypeError("host.agent needs a prompt");
    }
    for (const key of keys(given ?? {})) {
      if (!options.includes(key)) {
        throw new TypeError(`host.agent has no option "${key}"; use ${options.join(", ")}`);
      }
    }
    const { label = null, readonly = false, schema = null, model = null } = given ?? {};
    if (next >= maxAgents) {
      throw new Error(`a workflow can start at most ${maxAgents} agents`);
    }
    const seq = next++;
    const answer = new Promise((resolve) => waiting.set(seq, resolve));
    calls.push({ seq, request: { prompt, label, readonly, schema, model } });
    return freeze({ wait: () => answer });
  };
  defineProperty(globalThis, "host", { value: freeze({ agent }) });

  return freeze({
    args: (json) => parse(json),
    take: () => {
      const taken = stringify(calls);
      calls = [];
      return taken;
    },
    settle: (seq, json) => {
      waiting.get(seq)(parse(json));
      waiting.delete(seq);
    },
    text: (value) => (typeof value === "string" ? value : (stringify(value, null, 2) ?? "")),
  });
})
