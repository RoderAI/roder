---
roder: patch
roder-api: major
roder-app-server: patch
roder-commands: major
roder-config: major
roder-configure: patch
roder-core: major
roder-dynamic-workflows: major
roder-protocol: major
roder-sdk-python: major
roder-sdk-typescript: major
roder-tui: patch
---

# Rebuild workflows so scripts can use what their agents find

Workflow scripts now get each agent's real answer. Before, every script ran to the end before its first agent started, so later steps were given placeholder text.

- Workflows are `.js` modules in the format Grok Build uses: front matter, an exported async function, and `host.agent(prompt, options).wait()`. Old `.workflow.js` files no longer load.
- Ask for a workflow and the model can write, check and run one. Its report comes back to the conversation.
- `/deep-research` has a second agent check every claim and reports only what held up.
- Workflows work without turning subagents on. Before, that setup reported success without doing anything.
- Agents can be limited to reading, and can be made to answer in a JSON shape the script can rely on.
- A run pauses at its agent budget until you raise it. A run cut short when Roder exits can be resumed without repeating finished agents.
- "Always" now remembers that you approved a project's workflow.
- `roder workflows` is now `list`, `check`, `run`, `runs`, `show` and `resume`. In the app-server API, `workflows/start` and `workflows/check` replace `workflows/plan`, and `workflows/restartAgent` is gone.
- Removed settings that had no effect: `auto_with_ultracode`, `default_checkpoint_bytes`, `live_checks` and `deep_research_live`.
