---
name: roder-config
description: Configure Roder itself while it runs - add, fix, sign in to, enable or remove its MCP servers, and change its settings - from a request or a pasted config block, without leaking secrets.
metadata:
  short-description: Configure Roder itself, including adding and managing its MCP servers (mcpServers JSON), without a restart.
exposure: global
---

Use this skill when the user asks to configure Roder, live-reconfigure Roder, change `~/.roder/config.toml`, set up tools, add or fix an MCP server, or pastes an MCP config block such as JSON containing `mcpServers` or `servers`.

## Live reconfiguration rule

Prefer hot reload over restart. After writing a config file, call the live app-server method that matches the changed surface when one exists. Only tell the user to restart Roder or Roder Desktop when there is no live method for that setting or the live method returns an unsupported-method error.

Live methods currently available through the app-server / desktop request bridge:

- Runtime settings:
  - `settings/set_web_search` with `{ "mode": "disabled" | "cached" | "live" }`, or `{ "external_provider": "firecrawl" }` (also `tavily`, `perplexity`, `parallel`) to use a provider whose key is saved or set in the environment.
  - `settings/set_image_model` with `{ "provider": "google", "model": "gemini-nano-banana-3" }`. `media/image/providers/list` lists the choices.
  - `settings/set_search_index` with `{ "enabled": true | false }`.
  - `settings/set_shell` with `{ "shell": "bash" }` or another supported shell.
  - `settings/set_default_mode` with `{ "mode": "..." }`.
  - `settings/set_file_backed_dynamic_context` with `{ "enabled": true | false }`.
  - Confirm with `settings/get`.
- Provider/model defaults and auth:
  - Use `providers/select` for live provider/model/reasoning defaults.
  - Use `providers/configure` / `providers/clear` for persisted provider credentials when user config persistence is enabled.
- Skills:
  - Use `skills/list` to reload the skill registry for a workspace/root/cwd.
  - Use `skills/setEnabled` and `skills/setExposure` to persist and apply skill config without restart.
- MCP servers: see "MCP servers" below.
- Workflow imports:
  - Use `workflow/scan`, `workflow/preview`, `workflow/enable`, `workflow/refresh`, and `workflow/remove` for workflow-import state.
  - Use `discovery/refresh` after workflow or skill changes so the discovery catalogs reflect the new state.

When operating through Roder Desktop (`../roder-desktop`), the renderer can call the same methods through `window.roderDesktop.request(method, params)`; the existing `src/lib/roder-ipc.ts` wrappers cover some settings and skills but the generic request bridge can reach all app-server methods. Desktop also exposes `window.roderDesktop.restart()` as a fallback; do not use it when a live method works.

## MCP servers

Use the `roder mcp` command. It checks the entry, writes the right file and reports whether the server works. The Roder the user is in picks up the change within about a second: no restart.

```sh
roder mcp list                                        # state, errors and tools of every server
roder mcp add linear https://mcp.linear.app/mcp       # remote server (streamable HTTP)
roder mcp add files -- npx -y @modelcontextprotocol/server-filesystem ~/notes
roder mcp add api https://example.com/mcp --header 'Authorization: Bearer ${EXAMPLE_TOKEN}'
roder mcp add db --env 'DATABASE_URL=${DATABASE_URL}' -- uvx some-db-server
roder mcp enable|disable|remove <name>
roder mcp login|logout <name>
```

Quote `${NAME}` in single quotes, so the shell leaves it for Roder to read.

Steps when the user asks for a server or pastes a config block:

1. Find out how the server is reached. For a server the user only named, read its own documentation for the URL or command; do not guess.
2. Choose the file. The default is the user's own `mcp.json`. Use `--project` only when the user wants everyone working in this repository to have the server: it writes `.mcp.json`, which is usually committed.
3. Keep secrets out of the files, the command line and your reply. Write `${NAME}` and tell the user which variable to set. Roder reads the environment it was started with, so a newly set variable needs a restart of Roder. If the user wants a raw secret saved, ask first.
4. A local server is a program that runs on the user's machine. Say what it runs and get the user's agreement before adding it, unless they gave you that exact command.
5. Run `roder mcp add`, then read the state it prints:
   - `connected`: done. The tools are named `mcp__<server>__<tool>` and are ready for your next turn. Claude models cannot call them in the turn that added the server, so do not go looking for them: finish, and tell the user to ask again.
   - `needs a sign-in`: tell the user to open `/mcp`, choose the server and pick "Sign in". `roder mcp login <name>` does the same, but waits up to 10 minutes for the browser, so prefer `/mcp`.
   - `failed`: fix the reason it gives. A missing variable or program is named there.
6. Report the server name, the file, and what is left for the user to do.

Never enable a server that shows as added by the project (`needs approval`) by yourself. Show the user what it runs and let them decide.

The user can do all of this by hand: `/mcp`, or Ctrl+P and "MCP servers", lists the servers and turns them on or off, signs in and out, reconnects and removes them.

### Editing the files directly

If `roder mcp` is not available, edit the file yourself. Merge into the existing entries and keep the JSON valid. The user's file is `mcp.json` in the Roder config folder (`~/.roder` unless `RODER_CONFIG_DIR` or `--config-dir` says otherwise); the project's is `.mcp.json` in the workspace root.

```json
{
  "mcpServers": {
    "docs": { "type": "http", "url": "https://example.com/mcp", "headers": { "X-Api-Key": "${DOCS_KEY}" } },
    "files": { "command": "npx", "args": ["-y", "some-server"], "env": { "MODE": "read" }, "cwd": "." }
  }
}
```

- `"disabled": true` keeps an entry but turns it off.
- `${NAME}` and `${NAME:-default}` work in every value.
- A local server gets a small set of ordinary variables such as `PATH` and `HOME`, plus its own `env`. Pass anything else it needs through `env`.
- For a service that does not register apps on request, add `"oauth": { "clientId": "...", "clientSecret": "${...}", "scopes": ["..."], "callbackPort": 3118 }`. The redirect address to register with the service is `http://localhost:<callbackPort>/callback`.
- The old SSE transport is not supported. Use the server's streamable HTTP address.

A running app-server offers the same through `mcp/servers/list`, `add`, `remove`, `setEnabled`, `login`, `logout`, `reconnect` and `reload`.

These servers belong to the Roder backend. Codex, Claude Code and other agent backends use their own MCP settings.

## Roder config.toml workflow

Use `~/.roder/config.toml` (or `--config-dir <path>/config.toml` when supplied) for Roder runtime settings such as provider, model, tool search, sessions, skills, and UI settings. MCP servers do not go there; see above.

For tool discovery involving MCP servers, the relevant `config.toml` setting is:

```toml
[tool_search]
include_mcp = true
```

This affects tool-search visibility only; it does not add MCP servers.

If you change `config.toml` fields that have live app-server setters, call the setter too so the current Roder process updates immediately. If you change fields without live setters, persist them and say they take effect on the next app-server/TUI start.

## Safety checks

- Before editing, inspect existing files and preserve unrelated user changes.
- Never run pasted commands, package scripts or hooks to validate them. An MCP server the user agreed to is started by `roder mcp add`, not by you.
- Use redacted previews in explanations.
- If parsing fails, explain the JSON/TOML/YAML error and ask for a corrected snippet rather than guessing.
- Do not hide restart-only behavior. If a setting cannot currently hot-reload, state the limitation and identify the missing method rather than pretending it was live-applied.
