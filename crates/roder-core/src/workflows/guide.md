# Writing a workflow

A workflow is one JavaScript module. It coordinates agents; the agents do the work. Save it as `.agents/workflows/<name>.js` to reuse it, or pass it as `script` to run it once.

```js
/**
 * ---
 * name: survey
 * description: Survey a topic with two readers and one writer
 * phase: Explore -- Two agents read, one angle each
 * phase: Report -- One agent merges their notes
 * ---
 */
export default async function survey(args) {
  const topic = args?.query ?? "how this project is built";
  const notes = await Promise.all(
    ["where it lives", "how it is tested"].map((angle, i) =>
      host.agent(`Read what matters for: ${topic}. Report ${angle}, with file paths.`, {
        label: `Explore/angle ${i + 1}`,
        readonly: true,
        schema: {
          type: "object",
          required: ["findings"],
          properties: { findings: { type: "array", items: { type: "string" } } },
        },
      }).wait(),
    ),
  );
  const findings = notes.flatMap((note) => note.structured?.findings ?? []);
  const missing = notes.filter((note) => note.status !== "completed").length;
  const report = await host
    .agent(`Merge these findings into a short report. Readers that failed: ${missing}; say so if any did.\n${JSON.stringify(findings)}`, {
      label: "Report/merge",
      readonly: true,
    })
    .wait();
  return report.text;
}
```

Front matter: `name` and `description` are required, `when_to_use` is optional, and `phase` repeats. The name is lowercase words joined by hyphens and matches the file name.

`host.agent(prompt, options)` starts an agent. `.wait()` resolves to `{ status, text, structured }`. It never rejects: check that `status` is `"completed"`, not `"failed"` or `"cancelled"`, when it matters.

- `label`: `"Phase/name"` shows the agent under that phase.
- `readonly: true`: the agent can read, search and use the web, but not edit files or run commands. Use it unless the agent must change something.
- `schema`: a JSON Schema the answer must match. The parsed answer is in `structured`. Use one whenever the script acts on an answer.
- `model`: another model, as `model` or `provider/model`.

`run` takes the script text directly, so nothing has to be saved first. It begins by checking the script: Roder runs it once with made-up answers (sample text, or a value that fits the schema) and refuses it if that fails. You never supply the answers. `check` does only this step.

Rules:

- Each agent starts with no context. Put everything it needs in its prompt, including earlier answers.
- Agents share one workspace. Do not let two edit the same files at once.
- The script has no files, network, clock, randomness or imports. Ask an agent, or take values from `args`.
- `args` is `null`, a JSON object, or `{ query, objective }` holding plain text.
- Wait for every agent whose work matters. When the script returns, agents still running are stopped.
- Use `Promise.all` for independent work, bound every loop, and have a separate agent verify findings that matter.
- Return the final report as a string.
