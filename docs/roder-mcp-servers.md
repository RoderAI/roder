# MCP Servers

Roder runs [MCP](https://modelcontextprotocol.io) servers and gives their tools
to the agent as `mcp__<server>__<tool>`. You can ask Roder to set one up, or use
any of these:

- `/mcp`, or Ctrl+P and "MCP servers": see every server's state and tools, turn
  servers on or off, sign in or out, reconnect and remove.
- `roder mcp add|remove|enable|disable|login|logout|list`: the same from a shell.
  Run `roder mcp help` for the options.
- The config files below. A running Roder applies a change within about a second.

A server added while the agent is working is ready for its next turn.

## Files

| File | For |
| --- | --- |
| `~/.roder/mcp.json` (or `mcp.json` in `RODER_CONFIG_DIR`) | Your servers, in every project |
| `.mcp.json` in the workspace | Servers of one project |

A project server replaces one of yours with the same name.

```json
{
  "mcpServers": {
    "docs": {
      "type": "http",
      "url": "https://example.com/mcp",
      "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" }
    },
    "files": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "."],
      "env": { "MODE": "read" }
    }
  }
}
```

`${NAME}` and `${NAME:-default}` read Roder's environment when the server
connects. A local server only sees a few ordinary variables, such as `PATH` and
`HOME`, and its own `env`. Set `"disabled": true` to keep a server but turn it
off. Remote servers use streamable HTTP; the retired SSE transport works only
with Claude models.

## Project servers

Opening a repository never runs its programs. A project server that starts a
command or reads an environment variable stays off until you turn it on. That
approval is stored in your own Roder folder and covers the entry as it is now: if
the entry changes, Roder asks again.

## Signing in

A remote server without a configured credential can ask you to sign in. Pick
"Sign in" in `/mcp` and finish in the browser. Roder stores the login in
`~/.roder/auth/mcp`, readable only by you, renews it by itself, and sends it only
to the address you signed in to.

A service that does not register apps on request needs an `oauth` object:

```json
{ "url": "https://example.com/mcp", "oauth": { "clientId": "abc", "callbackPort": 3118 } }
```

Register `http://localhost:3118/callback` as its redirect address.
`clientSecret` and `scopes` are optional.

The browser returns to the machine Roder runs on, so sign in there when you use
Roder over a remote connection.

## Other backends

These servers belong to the Roder backend. Codex, Claude Code and other agent
backends keep their own MCP settings.
