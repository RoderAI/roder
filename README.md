# <img src="docs/images/roder-app-icon.png" alt="" width="48" align="absmiddle"> Roder

Roder is a coding agent you can run in your terminal and a Rust runtime you can build on. Open it in a repository to ask questions about the code, make edits, and run tests. If you're building your own agent, you can use the same runtime from Python, TypeScript, or a native Rust extension.

The [Cloudflare Worker distribution](deploy/roder-worker/README.md) runs durable turns in WebAssembly with SQLite storage per run.

Roder is in alpha. The protocol and extension APIs can change between releases.

[Roder Flash](crates/roder-gpui/README.md) is the native GPUI workspace. Run `roder flash` in your project with Roder Flash.app or `roder-flash` installed. Its app-server keeps running when you close the window.

Flash always runs in **Bypass** mode. Tools can edit files and run commands without asking for approval. Use the CLI in `default` mode if you want approval prompts.

## Quick start

[Choose Roder CLI, Flash, or both](https://dl.roder.sh/) on Apple Silicon Macs and Linux.
For the terminal app, run

```sh
curl -fsSL https://dl.roder.sh/install | bash
```

Use `/install/flash` for Flash or `/install/both` for both apps.
To preview the install plan, replace `bash` with `bash -s -- --dry-run`.

**Apple Silicon macOS** · Install with Homebrew.

```sh
brew install RoderAI/tap/roder
```

**Arch Linux and Omarchy** · Install the terminal app and Flash on x86_64 or
aarch64 with Python 3.11+ and pacman. Omit either package to install just one.

```sh
curl -fLO https://raw.githubusercontent.com/RoderAI/roder/master/scripts/install-arch.py
python3 install-arch.py roder roder-flash
```

Run `roder` in a project for the TUI or open **Roder Flash** from your
launcher. The installer verifies each download against its GitHub release
SHA-256 before asking pacman to install it. Rerun it for updates. These are
[standalone packages](docs/releases.md#arch-linux-packages), so `pacman -Syu`
doesn't update them.

**Other Linux distributions** · The installer verifies the release archive and puts the binary in `~/.local/bin`. Make sure that directory is on your `PATH`.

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

![Roder’s terminal menu with Models selected and options for runners and saved threads](docs/images/roder-terminal.png)

## Capabilities

| Capability | What you can do | Guide |
| --- | --- | --- |
| Models and providers | Switch models mid-conversation or set a default for new sessions. | [Model providers](docs/model-providers.md) |
| Coding and tests | Edit files and run your test suite locally or on a remote runner. | [Runner setup](docs/roder-remote-runners.md) |
| Plan review | Comment on a proposed step before approving the plan. Inspect the resulting diffs in the timeline. | [Plan review](docs/roder-plan-review-hunk-tracker.md) |
| Subagents | Delegate a code review and follow the subagent’s tool calls from the parent thread. | [Subagent setup](docs/roder-subagents.md) · [Traces](docs/roder-subagent-traces.md) |
| Project knowledge | Save decisions and runbooks as Markdown that you and Roder can search and edit. | [Knowledge base](docs/roder-knowledge.md) |
| Browser and desktop tools | Inspect a web app’s console in paired Chrome, or operate a macOS app through its windows and controls. | [Chrome](docs/roder-chrome-browser-extension.md) · [Desktop setup](docs/cua-computer-use.md) |
| Image generation | Generate an image in the terminal, preview it, and attach it to a later message. | [Terminal media](docs/roder-terminal-media-generation.md) |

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

For repeated local installs, use `make install-fast`. It installs to the same
location but uses a separate incremental build with less optimization. The
first build populates its own cache. Use `make install` for a release build.

On Ubuntu 24.04+ or Debian 13+, [download the Flash .deb](https://roder.sh/flash/#linux) for your CPU. In the download folder, run `sudo apt install ./roder-flash_*_$(dpkg --print-architecture).deb` and open **Roder Flash** from the app menu.

On Linux, run `make flash` to build the native workspace and CLI. Launch
`target/debug/roder-flash` or `target/debug/roder flash` in an X11 or Wayland session. See the [Linux setup](crates/roder-gpui/README.md#linux).

On macOS, run `make flash` to build the signed local app bundle with SSH helpers
for Mac and Linux on ARM64 and x86-64. Install mise and the Xcode command line
tools first. Mise provides the pinned Rust, Python, Mr. Boxington, Zig, and
cargo-zigbuild versions.
Launch it with `open "bin/Roder Flash.app"`.

For development, run `mise install` to set up the toolchain and `mise run rust:test` to run the Rust tests. [Release and contribution workflow](docs/releases.md)

To build the CLI with Mr. Boxington instead of sccache, run
`mise exec -- env -u RUSTC_WRAPPER mbx build -p roder --bin roder`.
On macOS, `make flash` and `make install` use Mr. Boxington; `make build` uses sccache.

## License

[MIT](LICENCE)
