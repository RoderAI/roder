# <img src="docs/images/roder-app-icon.png" alt="" width="48" align="absmiddle"> Roder

Roder is a coding agent you can run in your terminal and a Rust runtime you can build on. Open it in a repository to ask questions about the code, make edits, and run tests. If you're building your own agent, you can use the same runtime from Python, TypeScript, or a native Rust extension.

Roder is in alpha. The protocol and extension APIs can change between releases.

## Quick start

**Apple Silicon macOS** · Install with Homebrew.

```sh
brew install RoderAI/tap/roder
```

**Linux** · The installer verifies the release archive and puts the binary in `~/.local/bin`. Make sure that directory is on your `PATH`.

```sh
curl -fsSL https://github.com/RoderAI/roder/releases/download/latest/install.sh | bash
```

From your project directory, sign in with Codex and start a session. Choose a model your account can access. If you use an API key or a different provider, see the [provider setup guide](docs/model-providers.md).

```sh
roder auth login codex
roder --model roder/codex/gpt-6-sol
```

Try asking *“Where does this project handle configuration? Show me the entry point and one test that exercises it.”*

Press **Ctrl+P** to change models, select a runner, or resume a thread. **Ctrl+K** opens the command palette. [Terminal shortcuts](docs/roder-tui-keymap.md)

![Roder’s terminal menu with Models selected and options for plan mode, runners, and saved threads](docs/images/roder-terminal.png)

## What you can do

| Task | How it works |
| --- | --- |
| Work on code in a sandbox | Run commands and edit files locally, or select a remote runner for the thread. [Remote runners](docs/roder-remote-runners.md) |
| Delegate part of a task | Configure a subagent for a job such as code review, then inspect its tool calls from the parent thread. [Subagents](docs/roder-subagents.md) · [Trace viewer](docs/roder-subagent-traces.md) |
| Check a web app | Pair the Chrome extension to interact with a page in your signed-in browser and inspect console or network activity. [Chrome setup](docs/roder-chrome-browser-extension.md) |
| Generate an image | Ask for an image in the terminal, preview the result, and attach it to a later message. [Terminal media guide](docs/roder-terminal-media-generation.md) |

### A desktop task in action

In the macOS Calculator example, Roder clicks **6 × 7 =**. The test saves the Calculator window after each step and checks that the final display reads **42**.

<img src="examples/cua-macos/evidence/2026-10-08/native-model/final.png" alt="Calculator showing 42 at the end of Roder’s recorded run" width="240">

[Run the example](examples/cua-macos/README.md) · [Inspect the screenshots and run report](examples/cua-macos/evidence/2026-10-08/native-model)

## Build with Roder

The terminal talks to a local app server. Your own client can use that server to start a thread, stream tool calls, and respond to approval requests. [Python SDK](sdk/python/README.md) · [TypeScript SDK](sdk/typescript/README.md) · [App-server API](docs/app-server/api.md)

For an editor that speaks the Agent Client Protocol, run `roder acp` over stdio. [ACP setup](docs/roder-acp.md) · [OpenClaw integration](docs/openclaw-acp.md)

To add a provider or tool in Rust, implement `RoderExtension`. You can package it with the providers and tools your users need. [Extension API](docs/roder-extension-api.md) · [Custom distributions](docs/distributions.md) · [Architecture whitepaper](WHITEPAPER.md)

## Build from source

```sh
git clone https://github.com/RoderAI/roder.git
cd roder
make install
```

For development, run `mise install` to set up the toolchain and `mise run rust:test` to run the Rust tests. [Release and contribution workflow](docs/releases.md)

## License

[MIT](LICENCE)
