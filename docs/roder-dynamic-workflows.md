# Roder Dynamic Workflows

A workflow is a JavaScript module that coordinates agents and returns one report. Each agent call gives the script that agent's real answer, so it can branch, loop, verify and merge like ordinary code. The file format is the one Grok Build uses.

Workflows suit work that splits into many independent pieces and ends in one result. For one or two helpers, ask for a subagent instead.

## Use

```text
/deep-research <question>        research with every claim checked by a second agent
/survey how errors are reported  run the saved workflow `survey`
/workflow survey <arguments>     the same, when another command has that name
/workflow <task>                 have the model write a workflow for a task and run it
/workflows                       runs and controls
/workflows scripts               saved workflows, and files that were skipped and why
```

You can also just ask: "use a workflow to review every route handler". The model has a `workflow` tool for writing, checking and running them.

Runs continue in the background. When one ends, its report arrives in the conversation that started it. In `roder exec`, which exits with its turn, the model waits for the report instead.

From a shell:

```sh
roder workflows list
roder workflows check ./survey.js how errors are reported   # free
roder workflows run survey --agent-budget 20 how errors are reported
roder workflows runs
roder workflows resume RUN_ID
```

## Write

Save a workflow as `<name>.js` in `.agents/workflows/` for a project, or `~/.roder/workflows/` for yourself. It works as soon as it is saved.

```js
/**
 * ---
 * name: survey
 * description: Survey a topic with two agents that read and one that merges
 * phase: Explore -- Two agents read the code, one angle each
 * phase: Report -- One agent merges their notes
 * ---
 */
export default async function survey(args) {
  const topic = args?.query ?? "how this project is built and tested";
  const notes = await Promise.all(
    ["where it lives in the code", "how it is tested"].map((angle, i) =>
      host
        .agent(`Read what matters for: ${topic}. Report ${angle}, with file paths.`, {
          label: `Explore/angle ${i + 1}`,
          readonly: true,
        })
        .wait(),
    ),
  );
  const found = notes.filter((note) => note.status === "completed").map((note) => note.text);
  const report = await host
    .agent(`Merge these notes into one short report:\n\n${found.join("\n\n---\n\n")}`, {
      label: "Report/merge",
      readonly: true,
    })
    .wait();
  return report.text;
}
```

Front matter keys are `name` and `description`, which are required, `when_to_use`, and `phase`, which repeats. The name must match the file name. Write the export as `export default async function`; arrow functions are not supported there.

The function receives `null` with no arguments, a JSON object when you pass one, and otherwise `{ query, objective }` holding your text. What it returns is the report.

`host.agent(prompt, options).wait()` resolves to `{ status, text, structured }`, where `status` is `"completed"`, `"failed"` or `"cancelled"`. It does not reject.

| Option | Effect |
| --- | --- |
| `label` | The agent's name. `"Phase/name"` lists it under that phase. |
| `readonly` | The agent can read, search and use the web, but cannot edit files or run commands. |
| `schema` | A JSON Schema for the answer. The parsed value is in `structured`. An agent whose answer does not match gets one chance to correct it. |
| `model` | `model` or `provider/model`. The default is the conversation's model. |

Wait for every agent whose work matters: when the script returns, agents still running are stopped.

Scripts cannot read files, use the network, import modules, or use the clock or random numbers. Agents do that work.

## Permissions

- **Starting:** built-in workflows and your own start at once. One from the project asks first, and "always" remembers that exact text in that workspace; an edited file asks again. When the model starts a workflow, your permission mode decides.
- **Running:** each agent is an ordinary Roder conversation with the permissions of the one that started it. Its approval requests appear as usual. `readonly` is enforced when a tool is called, whatever the permission mode.
- **Nesting:** an agent cannot start another workflow.

With `roder workflows run`, naming the workflow approves it. Its agents have nobody to ask, so their requests for approval are refused.

## Limits, pausing and resuming

A run that needs more agents than its budget (128 by default, at most 1,024) pauses and says so. Continue it with a higher budget: `/workflows resume RUN_ID 300`. You can also pause a run yourself. Agents already working finish, and no new ones start.

Every answer is saved before the script sees it. If Roder exits during a run, the run shows as interrupted, and resuming it replays the saved answers and continues from there. Only agents that had not finished run again. A stopped run cannot be resumed.

Before running a script that has not been saved, Roder runs it once with made-up answers and refuses it if that fails. `check` does only this, for any script.

Runs are kept in `~/.roder/dynamic-workflows/runs/`, readable only by you.

## Config

```toml
[dynamic_workflows]
enabled = true
max_concurrent_agents = 16
max_agents_per_run = 128             # the default budget
default_agent_timeout_seconds = 1800
default_run_timeout_seconds = 14400
max_report_bytes = 65536
workspace_workflows_dir = ".agents/workflows"
user_workflows_dir = "~/.roder/workflows"

[dynamic_workflows.approval]
require_approval = true              # ask before running a project's workflow
allow_always_for_script_and_workspace = true
consent_ttl_seconds = 86400          # optional; "always" lasts for good without it
```

Each setting has an environment override: `RODER_DYNAMIC_WORKFLOWS_DISABLED`, `_ENABLED`, `_MAX_AGENTS`, `_MAX_CONCURRENT_AGENTS`, `_AGENT_TIMEOUT_SECONDS`, `_RUN_TIMEOUT_SECONDS`, `_MAX_REPORT_BYTES`, `_WORKSPACE_DIR`, `_USER_DIR`, `_REQUIRE_APPROVAL`, `_ALLOW_ALWAYS_APPROVAL` and `_CONSENT_TTL_SECONDS`, all with the `RODER_DYNAMIC_WORKFLOWS` prefix.

App-server clients use the `workflows/*` methods in [`docs/app-server/api.md`](./app-server/api.md). The singular `workflow/*` methods are for importing other tools' setup and are unrelated.
