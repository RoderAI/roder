## 0.7.94 (2027-01-02)

### Fixes

#### Show SuperGrok as Grok Build and make its sign-in more reliable

- The SuperGrok provider is now shown as Grok Build. Its id is still `supergrok`, so saved settings and threads keep working, and `grok-build` is accepted too.
- If you have not signed in to it in Roder, Roder uses the Grok Build CLI's sign-in when that is an xAI account. It only reads that sign-in. Grok Build sign-ins through Cursor still need `roder auth login supergrok`.
- The saved sign-in is now readable only by you.
- Several Roder processes no longer refresh the sign-in at the same time, which could sign you out.
- When xAI rejects a token early, Roder refreshes it and retries instead of failing the turn.
- Sign-in and refresh requests now time out instead of hanging.

## 0.7.93 (2027-01-02)

### Fixes

#### Use Grok 4.7 across providers and apply its reasoning effort

Grok 4.7 is now the default OpenRouter model and is in the built-in Cursor model list. xAI and SuperGrok now send the reasoning effort you choose for Grok 4.7; before, it was ignored. On OpenRouter, Grok 4.7 and 4.6 offer low, medium, high and xhigh effort, with high as the default.

## 0.7.92 (2026-12-28)

### Features

#### Sign in to Roder Cloud from the browser

`roder auth login roder-cloud`, `/auth roder-cloud` and Accounts in Flash now sign in through your browser and load the models on sale. App-server clients can call `auth/roder-cloud/login`, `status` and `logout`.

Roder Cloud turns now stream and can call tools, use images, reason and run at the `fast` and `ultrafast` service tiers. The built-in `roder.cloud/*` model names are gone, because the list comes from the service, and no base URL needs to be set.

## 0.7.91 (2026-12-28)

### Fixes

#### Move queued prompts with arrow buttons

Each queued prompt in the terminal now has up and down buttons beside edit, steer and del. Click one to move that prompt a place earlier or later.

## 0.7.90 (2026-12-28)

### Fixes

#### Reorder queued prompts

You can now move any queued prompt to any place in the terminal. Drag its row, or press Alt+Up or Alt+Down to pick one, Up and Down to choose another, and Alt+Up and Alt+Down to move it. Enter finishes. Before, Alt+Up and Alt+Down only sent the first prompt to the back or the last to the front. With more than three queued prompts, the list scrolls to the one you picked.

## 0.7.89 (2026-12-28)

### Fixes

#### Choose the image model from the menu, and update Gemini

Ctrl+P has a new "Image model" screen with every OpenAI and Google image model. Your choice is saved and applies to running threads, and Roder uses it unless you ask for another model. If the provider has no API key yet, you can paste one there.

- Google images now default to Nano Banana 3, with sizes up to 8K and transparent backgrounds. Nano Banana 2.1 and Nano Banana 2 Lite are new too.
- Gemini and Vertex AI add Gemini Helium (the new default), Neon, Carbon, Hydrogen, 3.6 Flash and 3.5 Flash-Lite. Gemini 3.5 Flash, 3.7 Flash, 3 Flash Preview and 3.1 Flash-Lite Preview are no longer listed.
- Each Gemini model offers only the thinking levels Google accepts, including `xhigh` where supported.
- Gemini's thinking is shown as it works, and thinking tokens count as output in usage.
- A blocked prompt or an error in the middle of a Gemini reply is reported instead of ending the turn silently.
- The Gemini API key is no longer part of the request URL.

## 0.7.88 (2026-12-28)

### Fixes

#### Set up MCP servers from inside Roder

Ask Roder to add an MCP server and it can now do it by itself, without a restart. `/mcp`, or Ctrl+P and "MCP servers", shows every server with its state and tools, and lets you turn it on or off, sign in or out, reconnect or remove it. `roder mcp` does the same from a shell.

- Local servers (a `command`) now work with every model, not only Claude.
- `~/.roder/mcp.json` is read without setting `RODER_CONFIG_DIR`, and changes to it or to a project's `.mcp.json` apply right away.
- Servers that need a sign-in open the browser. Logins are stored privately and renewed automatically.
- A project server that runs a program or reads your environment stays off until you allow it.
- `${NAME}` in a server entry reads an environment variable.
- The terminal opens without waiting for MCP servers to answer.

## 0.7.87 (2026-12-28)

### Fixes

#### Generate images with GPT Image 2.6

OpenAI image generation now defaults to `gpt-image-2.6-flare`, and `gpt-image-2.6-sunburst` is available for detailed work and editing. The GPT Image 2.5 models stay selectable. The image tool no longer suggests the older `gpt-image-2` to agents.

## 0.7.86 (2026-12-28)

### Fixes

#### Scroll smoothly in the terminal

The mouse wheel and trackpad now glide through the transcript, side chat, agent view and tool details instead of jumping about ten rows at a time. A burst of trackpad events redraws at most 60 times a second, and frames no longer tear in terminals that support synchronized updates. Clicking or pressing a key stops the glide. Set `smooth_scroll = false` under `[tui]` to jump as before; `scroll_speed` still sets the distance.

## 0.7.85 (2026-12-28)

### Fixes

#### Inspect MCP calls in the terminal

Click an MCP call, or select it and press Enter, to see its arguments and result. Calls that Claude Code runs itself, such as Claude in Chrome, now report their real output and errors. They stay marked as running until the result arrives, and calls without arguments no longer look stuck.

## 0.7.84 (2026-12-28)

### Fixes

#### Show links inside bold text as links

Markdown links inside bold or italic text now show as a clickable label instead of raw `[label](url)` text. Bare `http://` and `https://` addresses are clickable too, and underscores in addresses and names like `foo_bar_baz` are no longer dropped.

## 0.7.83 (2026-12-28)

### Fixes

#### Open the model menu instantly

Ctrl+P opens at once instead of waiting for every provider. Model lists come from `models-cache.json` and refresh in the background when they are stale, including Roder Cloud and custom providers, which used to fetch on every open. Listing models no longer tries to renew an expired SuperGrok sign-in. A failed refresh waits a minute before trying again, and providers no longer overwrite each other's cached lists.

## 0.7.82 (2026-12-27)

### Features

#### Add DeepSeek to the released CLI, with its current models

- The released `roder` now includes DeepSeek. Before, only custom builds had it. Set `DEEPSEEK_API_KEY` to
  use it.
- DeepSeek now offers `deepseek-flash` (V4.1 Flash, the new default) and `deepseek-v4-pro`, both with their
  full 1M-token context instead of 128K. The old names `deepseek-chat`, `deepseek-reasoner` and
  `deepseek-v4-flash` all ran the same Flash model and are no longer listed.
- `deepseek-flash` can see images, including screenshots from tools. Images sent to `deepseek-v4-pro`, which
  cannot see them, are replaced with a note so that it does not guess.
- Turns with thinking on no longer fail when DeepSeek calls a tool without thinking first.
- Token usage now counts reasoning tokens for DeepSeek and other Chat Completions providers.
- `roder exec --image` sends the image. Before, it was dropped without an error for every provider.
- `roder exec --json` reports `reasoning_output_tokens` instead of always 0.

## 0.7.81 (2026-12-27)

### Fixes

#### Let edits delete text, and keep output when a command times out

- `edit` and `multi_edit` accept an empty `new_string`, so agents can delete text. `write_file` can write
  an empty file, and other tools can take blank values. Roder used to reject these calls before they ran.
- When a local shell command times out, the agent now sees what it printed before the timeout.
- `roder exec` no longer sometimes crashes at the end of a run when its output has been closed.

## 0.7.80 (2026-12-27)

### Features

#### Show the command in Run rows

**Run** rows in the timeline now show the command that ran, cut to the width of the terminal. They used
to show a short name such as `gh pr view`, or just `shell command` for scripts Roder could not name.
Expand a row to see the whole script. Rows that only read, search, write or edit files keep their short
names.

## 0.7.79 (2026-12-27)

### Fixes

#### Plan workflows with /workflow

Typing the word "workflow" in a prompt no longer opens the workflow planner or takes over Enter and Esc. Use `/workflow <task>` to draft a workflow. The `trigger_word_enabled` setting and `RODER_DYNAMIC_WORKFLOWS_TRIGGER_WORD` variable are gone.

## 0.7.78 (2026-12-25)

### Fixes

- Claude Code models can use the tools of an MCP server only Roder is connected to. Before, all `mcp__` tools were hidden from Claude Code.

## 0.7.77 (2026-12-24)

### Fixes

- `--model` no longer changes your default model. `roder exec` never writes your config, and stops with an error when the `--model` provider is unknown or has no credentials instead of running another model. In a TUI started with `--model`, changing the model or effort applies to that session only.

## 0.7.76 (2026-12-24)

### Features

#### Ask decisions models

The new `decisions` extension asks models that answer a typed question with one of the offered options
and its probability instead of text. It works with every model on OpenRouter's Decisions API, such as
Cloudflare Clef, Google Gemini Decision, Parallel Decisions and TypeSafe Jev, and uses your OpenRouter
key.

Extensions can register such a provider with `ExtensionRegistryBuilder::decision_provider`. A question
that the model refused or left out is reported as unanswered, and a request can demand endpoints that
keep nothing of it.

## 0.7.75 (2026-12-24)

### Features

#### Name long commands, and other display fixes

- Rows for long shell commands no longer show just **Run**. Commands over 500 characters lost their text
  before they reached the screen.
- Thinking blocks no longer end with extra blank lines.
- The rows in the context popup now add up to the total. Input read from cache is listed separately,
  since it is part of the other rows.
- If the chosen web search provider has no API key, Roder says at startup and in the menu that search
  is off.

## 0.7.74 (2026-12-24)

### Fixes

#### Upgrade the Claude Code provider to `claude-code-sdk-rust` 0.6.0

Brings the provider to parity with the Python Claude Agent SDK v0.2.203. Option values that begin with dashes, such as a system prompt, are no longer read as `claude` flags.

## 0.7.73 (2026-12-24)

### Fixes

#### Bring back queued prompts reliably

If another Roder still had a thread open for a moment, or a program was starting at the wrong time, a
restarted Roder could hide that thread's queued prompts and unfinished draft, and stop saving new ones
for the whole session. It now keeps trying, and brings them back once the thread is free.

If a thread stays open in another Roder, or its saved drafts can't be read, the conversation says so.
Recovered prompts still wait for you to press Enter.

## 0.7.72 (2026-12-23)

### Fixes

#### Keep Claude Code warnings off the screen

Messages that the `claude` CLI prints, such as `[claude-code:unrecognized_model]`, no longer appear on
top of the status line. If Claude Code crashes, the error in the conversation now includes the last
thing it printed.

## 0.7.71 (2026-12-23)

### Features

#### Click the model or reasoning effort to change it

In the top row and under the prompt, clicking the model opens the models menu, and clicking the
reasoning effort opens the effort menu for the current model.

Opening the menu in a resumed thread no longer makes Roder show your default model instead of the
thread's.

## 0.7.70 (2026-12-23)

### Fixes

#### Claude Code gets no tools when a request offers none

A request without tools, such as `roder exec` with an empty allowlist, left Claude Code's own tools
(Bash, Read, Edit and the rest) switched on. They are now off, and so are the Claude-in-Chrome
browser tools. With `tool_choice: none`, MCP servers from your Roder config are not loaded either.

## 0.7.69 (2026-12-23)

### Features

#### Show the current folder in the top row

The top row now shows the folder you are working in, such as `~/w/roder`, instead of the thread ID.
On narrow terminals it is shortened to its last parts. The thread ID is still printed in the resume
command when you exit.

## 0.7.68 (2026-12-23)

### Features

#### Open images and links on your own computer in Rex

In a Rex terminal, **Open** under an image or video, links in replies and API key pages now go through
`rex open`. They open on the computer you are using, not the machine Roder runs on.

If something can't be opened, Roder now says why in the conversation.

Rex only allows this when **Remote Control** is on in that computer's Rex.app, under Settings > General.

## 0.7.67 (2026-12-23)

### Features

#### Show what shell commands do

Shell rows now name the files a command reads and the patterns it searches for, even when it starts with
`cd`, prints headings or loops over files. For example, `cd app && cat a.rs; sed -n 1,40p b.rs` shows as
`Read a.rs, b.rs:1–40` instead of `Run commands cd, cat +1 more`.

Commands that change something lead with that: `Run cargo test`, `Edit a.rs`, `Write notes.md`.

## 0.7.66 (2026-12-23)

### Features

#### Use a 500K context window for Claude models

Claude models on Anthropic and Claude Code now work to a 500,000-token context window, the same as
GPT and Codex models. Before, Roder showed 1M, while Claude Code compacted at its own limit.

The setting in Settings > Context window now covers Claude too. Set it to 1000000 to use the full
window.

## 0.7.65 (2026-12-23)

### Features

#### Ask a side question while Roder works

`/side` opens a side chat about the current conversation, even while a turn is running. `/btw` does
the same. The side chat can read and search files but not change them. The main thread never sees
it, and Esc closes and deletes it.

## 0.7.64 (2026-12-23)

### Fixes

#### Run Flash Project work autonomously

Inherit Flash's bypass policy for coordinator messages, worker assignments and automatic reviews. Avoid routine confirmation requests and leave outstanding prompts untouched.

## 0.7.63 (2026-12-23)

### Fixes

#### Keep separate assistant messages apart while streaming

Two assistant messages in a row no longer run together as one sentence in the live transcript. This
mostly showed up with Claude Code, when it looked up tools between the two messages.

## 0.7.62 (2026-12-23)

### Features

#### Switch web search providers without a restart

Choosing Firecrawl, Tavily, Perplexity or Parallel in Settings > Web search provider now applies
right away, in open threads too. So does going back to hosted search or turning it off.

The menu also shows where each API key comes from: a saved key, or an environment variable such as
`FIRECRAWL_API_KEY`. You can switch from a saved key to the variable there.

## 0.7.61 (2026-12-22)

### Features

#### Choose how streamed text appears

New text in the terminal UI now lands white-hot and cools like an ember. Silk, Decrypt, Stardust and
Off are the other choices, under Settings > Text animation, with a live preview.

Long replies no longer scroll their last lines out of view when many paragraphs wrap.

## 0.7.60 (2026-12-22)

### Fixes

#### Drag a sidebar thread or terminal into a split

Drag any thread or terminal from the Flash sidebar onto a pane to open it in a split. The highlighted half shows whether it opens on the left, right, top or bottom. A thread that is already on screen moves to the new position.

## 0.7.59 (2026-12-22)

### Features

#### Set web search API keys from the menu

Choose Firecrawl, Tavily, Perplexity or Parallel under Web search provider to paste its API key.
Ctrl+O opens the page where that provider creates keys. All four are now in the standard build, so a
saved key works after a restart. The menu lists only the providers that your build includes.

Ctrl+O on a model provider's key screen now opens that provider's own page. Most providers opened
OpenCode's site before.

## 0.7.58 (2026-12-22)

### Fixes

#### Open new Flash terminals in a split

A new terminal now opens in a split below the chat instead of replacing it. If a terminal is already focused, the new one opens to its right.

## 0.7.57 (2026-12-22)

### Fixes

#### Show new threads at the top of the Flash sidebar

A new thread now appears first in the project's thread list instead of below every open thread, including when you have reordered threads by hand. Bookmarked and automated threads keep their own sections above it.

## 0.7.56 (2026-12-22)

### Features

#### Ask a thread to do something on a schedule

Say "do this every 2 hours" or "check CI every weekday at 9" in a Roder Flash thread. Roder saves the schedule with the thread, runs it in the same conversation even with the window closed, and moves the thread to an **Automations** section in the sidebar. Pause or remove it from the thread's menu. The automations API also now opens its default store instead of failing on an unexpanded `~`.

## 0.7.55 (2026-12-22)

### Features

#### Play videos in the terminal

Ask Roder to show you a video and it plays in the transcript, with Play, Pause and Open buttons.
Playback is silent, needs ffmpeg, and works in Rex, Ghostty and Kitty. `view_image` now accepts
MP4, MOV, WebM, MKV and AVI files and gives the agent a contact sheet of frames.

Choosing a web search provider that is not available no longer stops Roder from starting. Web
search is turned off with a warning instead. Resumed threads no longer show raw image data in tool
rows.

### Fixes

#### Set up computer use from a failed action or the command menu

When macOS blocks a desktop action, Flash now shows **Set up computer use** beside it. The same dialog is in the command menu (⌘K). It requests Accessibility and Screen Recording, checks whether this project's server has them, and restarts the server and reopens your threads when it needs to.

## 0.7.54 (2026-12-22)

### Fixes

#### Wrap long issue titles in the Flash Project panel

Long issue titles now wrap beside the status menu instead of running underneath it and off the edge of the panel.

## 0.7.53 (2026-12-22)

### Features

#### Use the terminal UI with the mouse

Menus, dialogs, pickers and completion lists in the terminal UI now respond to the mouse. Click a
row to choose it, scroll with the wheel, click a key hint such as `Esc close`, or click outside a
menu to close it. A new Menu button at the bottom right opens the main menu. Tool approvals only
respond to their own buttons.

Clicking anywhere on an inline image opens it. Buttons are filled and light up under the mouse.

## 0.7.52 (2026-12-22)

### Features

#### Show images inline in Rex and give them Open and Copy buttons

The terminal UI now recognises Rex and draws attached, viewed and generated images in the
transcript. Images are centered and larger, with `[Open]` and `[Copy]` beneath them. Generated
images stay visible after a finished turn folds its tools, and images return after a resize.

## 0.7.51 (2026-12-22)

### Features

- `roder exec` now rejects unknown options, accepts `--effort`, `--service-tier` and `--verbosity`, adds piped input to a prompt given as an argument, and stops cleanly on SIGTERM or when its output is closed. `exec resume` honors `--model`, and `resume --last` stays in the current directory unless `--all` is given.

### Fixes

- One damaged thread no longer stops Roder from starting. Its metadata is rebuilt when its workspace and tool limits are still readable, and the damaged file is kept beside it; otherwise only that thread stays closed.
- Context estimates now count each image by its size instead of a flat 1,600 tokens, so compaction starts closer to the right time.
- MCP servers that list their tools over several pages now offer all of them, and one invalid or oversized message from a local MCP server fails only the call it answers.
- Ctrl shortcuts such as Ctrl+C and Ctrl+D work with Russian, Ukrainian, Greek, Hebrew, Arabic, Korean and Thai keyboard layouts active.
- File tools refuse named pipes, devices and files over 512 MB instead of hanging or exhausting memory.

## 0.7.50 (2026-12-22)

### Fixes

- Turning reasoning off now works for OpenAI and Codex models that support it. Roder left the setting out of the request, so models such as GPT-6 Luna used their own default effort instead.

## 0.7.49 (2026-12-22)

### Fixes

- Start normally when user and project MCP configs define the same server; the project's definition is used.
- Keep accented characters and emoji intact in command output that arrives in several pieces.

## 0.7.48 (2026-12-21)

### Features

#### Add Claude Opus 5.6 and Claude Sonnet 5.6

Claude Opus 5.6 and Claude Sonnet 5.6 are available through Anthropic, Claude Code, and OpenRouter. Auto routing and model fallback prefer them over their 5.5 versions. Direct Anthropic requests to Sonnet 5.5 and the 5.6 models no longer send the forced tool choice that those models reject.

## 0.7.47 (2026-12-21)

### Fixes

- Automatically continue interrupted Claude Code sessions after temporary network failures without resending the original task.
- Show streamed Claude Code reasoning only once when the final message repeats it.

## 0.7.46 (2026-12-20)

### Fixes

- Include Antigravity in the default Agent backend picker and enable its guided setup and sign-in commands.

## 0.7.45 (2026-12-20)

### Fixes

- Launch the macOS Flash server as a separate helper so Finder can reopen Flash while a workspace stays running.

## 0.7.44 (2026-12-19)

### Fixes

- Choose GPT-6.3 Astra Persistent directly from the model picker on OpenAI and Codex connections that advertise persistent reasoning.
- Keep the active prompt and matched tool calls across local context compaction and restart. Cover the entire older history when summarizing, including when the summary request exceeds the model window.
- Set up Chrome from Flash browser activity or the command palette. Flash verifies and unpacks the extension, guides you through Chrome approval, and pairs with the local project without copying a token.
- Keep Flash follow-ups and attachments until their turns finish successfully. Pause for review after failures, group repeated errors, and show stepped questions with custom answers above the composer. Support Boat terminals and simplify image and change previews.

#### Pair Roder Mobile from the Flash command palette

Choose Quick Connect Mobile, select a trusted local or Tailscale address,
and scan the QR code in Roder Mobile. Stop sharing revokes the mobile link
and closes connections without changing the browser extension pairing.

## 0.7.43 (2026-12-15)

### Features

- Keep terminal turns running with `roder --persistent`. Switch threads, recover drafts and queued inputs, inspect edits and project workers, and edit goals without replacing the current prompt. Search models by provider and effort, recover expired sign-ins, and navigate folded work in long transcripts.

## 0.7.42 (2026-12-15)

### Features

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

## 0.7.41 (2026-12-15)

### Fixes

#### Dictate into Flash with your ChatGPT sign-in

Use a configured speech provider independently of the chat model. Flash now records directly on macOS, shows microphone levels, and lets you confirm or cancel before transcribing into the draft.

## 0.7.40 (2026-12-15)

### Fixes

- Offer Persistent reasoning for GPT-6.3 Astra in Roder and Flash, preserving server timing across tool calls.

## 0.7.39 (2026-12-15)

### Fixes

- Edit, pause, resume or clear a goal directly from the Flash composer without disturbing a message draft.

## 0.7.38 (2026-12-15)

### Fixes

- Inspect an indented Chrome page outline, target controls by role and accessible name, reload a tab, and wait for visible or hidden elements in Flash.

## 0.7.37 (2026-12-14)

### Fixes

- Use Chrome captions, staged uploads, site downloads, and optional history and bookmark access from Flash.
- Show Chrome actions and the latest visible tab preview in Flash. Start Chrome in Control mode and respect the extension's site permissions.

## 0.7.36 (2026-12-14)

### Fixes

- Sign back in to Claude Code from Flash after a local OAuth session expires.

## 0.7.35 (2026-12-14)

### Fixes

- Set up Mac permissions and start a Codex, Claude Code or other provider session from Roder Flash.

## 0.7.34 (2026-12-14)

### Fixes

- Keep incoming messages in order while context compaction finishes instead of cancelling and restarting it for each new message.

## 0.7.33 (2026-12-14)

### Fixes

- Show context compaction as a single updating divider in Flash, with before and after token counts and elapsed time instead of repeated System messages.

## 0.7.32 (2026-12-14)

### Fixes

- Name new Flash conversations with concise task titles instead of clipped opening prompts. Update the sidebar and bookmarks in the background while preserving manual names.

## 0.7.31 (2026-12-14)

### Fixes

- Guide agents to inspect live app and Simulator windows with built-in computer use when enabled. Filter windows by app or title, keep window IDs inline on busy desktops, and report missing macOS permissions.

## 0.7.30 (2026-12-14)

### Fixes

#### Coordinate a local Flash project from its sidebar

Open `.roder/project` to share a component canvas and SQLite issue board with a persistent Roder coordinator. Choose its model and reasoning effort. Persistent mode follows up on Doing issues and contacted workers across sessions. Automatic reviews use model credits and default to 24 per UTC day per project while attached. Choose Workers only to disable issue checks or Pause to disable all automatic reviews.

## 0.7.29 (2026-12-14)

### Fixes

- Flash detects an existing Codex Desktop sign-in for local projects, even when the Windows app is absent from PATH.

## 0.7.28 (2026-12-14)

### Fixes

- Switch between bookmarked Flash threads by keyboard and see automatic local Git badges for linked worktrees, unmerged commits and unstaged files.

## 0.7.27 (2026-12-14)

### Fixes

- Give Flash plans a collapsible checklist and completion meter. Pin the current thread goal to the composer with status, full text and usage on hover.

#### Load Flash chart and card instructions on demand

Flash now points to the built-in `flash-a2ui` skill in the Roder system prompt. The agent can read A2UI 1.0 examples when a chart or card is needed. Ordinary turns no longer carry a copy of the format guide.

## 0.7.26 (2026-12-14)

### Fixes

- Show queued image attachments inline in Flash conversations after dispatch, with clickable previews and a filename fallback.

## 0.7.25 (2026-12-14)

### Fixes

#### Build Roder with Rust 1.100.1

Use the latest stable Rust patch release for CLI builds.

## 0.7.24 (2026-12-14)

### Fixes

- Smooth split-pane focus and composer transitions in Roder Flash, add Cmd+Enter to steer a running turn, and show accepted queued steers in the thread.

## 0.7.23 (2026-12-14)

### Fixes

- Flash detects signed-in local Codex installations and adds browser sign-in, provider logos and compact model search to the command palette.

## 0.7.22 (2026-12-14)

### Fixes

- Launch Flash on Linux with `roder-flash [PROJECT]` or `roder flash [PROJECT]`. Both commands support `--help` and `--version` without a display.

#### Keep Codex sign-in links and browser diagnostics out of the terminal UI

The CLI still prints a manual sign-in link. If the browser cannot launch from the provider picker, the picker reports how to sign in from the CLI.

## 0.7.21 (2026-12-14)

### Features

- Run Roder inside ComputeSDK sandboxes and attach Flash over the private RPC stream. Manage sandbox lifecycles through MCP and use the remote workspace for agent work.

## 0.7.20 (2026-12-14)

### Features

- Manage a local API key and ComputeSDK cloud sandboxes in Flash and use them from chat through the built-in flash-sandboxes skill and MCP tools.

### Fixes

#### Run Roder Flash on Linux with Ctrl shortcuts and clear startup errors for unavailable displays.

Flash also omits empty token counts when a streaming provider reports no usage.

#### Connect Flash to Boat and SSH machines

Choose **Sandboxes → Boat** from the project switcher to sign in, manage private machines, and attach a Flash workspace. Set up the current GitHub project on a Boat machine or SSH host without copying local credentials.

#### Reduce memory and background activity in Roder Flash

Flash and its persistent daemon share event payloads across readers and reserve less memory for idle threads. Idle tabs wake on input and server activity. Streaming still saves every event, while the searchable history index catches up in batches and before reads.

Rust callers that name the event subscription type should use `roder_api::events::EventReceiver`. Its `recv` and `try_recv` methods return owned envelopes. Read-only consumers can use `recv_shared`. The native window input sender now uses Tokio's unbounded channel. The app-server wire format is unchanged.

#### Manage saved conversations from the Flash thread menu

Right-click a thread to rename, pin, fork, copy, archive or delete it, or open its project folder in Finder or Terminal. Move a local Roder conversation to a different project while keeping its history and draft. To hide it from the current project, choose **Remove from project**. Search for **Restore thread** in **⌘K** to bring it back.

## 0.7.19 (2026-12-14)

### Fixes

#### Update the Roder CLI to roder-tui 0.4.37

The standalone CLI continues to load themes from disk. To use the new Flash palettes in the terminal, copy the desired CSS files from the repository's `themes/` directory into `~/.roder/themes/` and select a theme in the command palette.

## 0.7.18 (2026-12-13)

### Fixes

#### Find skills, plugins and files in the Flash composer

Type `$` to search skills or `@` to find installed plugins and workspace files. Browse suggestions with the arrow keys and insert a match with a click, Tab or Return. Escape keeps the typed text. Completion preserves surrounding spaces and ignores prices and email addresses.

#### Scroll continuously through long Flash conversations

Flash loads older messages as you scroll up and keeps your place and text selection as they arrive. Tighter spacing lets you see more messages, tool calls and threads at once. Drag the scrollbar to move through loaded history, or hover over the marks on the left to preview a turn and click to jump. The counter shows your current turn and how many are loaded.

Use **⌘⌥↑** and **⌘⌥↓** to step between turns. **⌘Home** jumps to the beginning, **Esc** cancels the jump, and **⌘End** follows the latest reply. Flash reuses unchanged messages when editing or streaming, and both Flash and the terminal insert older history in batches.

#### More compact conversations in Roder Flash

Flash uses smaller text across messages, the composer and controls. Markdown tables have aligned columns, clear headers and tab-separated copying. Lists wrap under their text and keep nested items indented. Code blocks highlight common languages, and wide code and tables scroll sideways within the conversation.

#### Keep model changes out of the Flash conversation

Changing the model or reasoning effort updates the composer without adding a System message to the thread. Flash still shows errors when a change fails.

#### Keep project knowledge with the active workspace

Knowledge tools now save, list and search documents in the current thread’s project by default, including when several projects share one Flash daemon. Explicit scopes still take precedence.

#### Organize Flash by project

Open local folders and SSH workspaces side by side. Drag project tabs to reorder them, bookmark projects for quick access, and use the collapsible sidebar to switch between open and recent threads in the active project. Flash restores the layout, selected threads and drafts on relaunch. The conversation no longer repeats the project name and branch above messages.

#### Drag queued follow-ups into order in Flash

Flash shows queued messages and image thumbnails just above the composer. Drag a message to reorder it or use the **…** menu to edit or move it. Its attachments move with it, and the daemon keeps the new order when you close Flash. Steer or delete a follow-up directly from its row.

#### Resume queued Flash messages after a restart

Flash restores each thread’s queued messages, attachments and ordering when you reopen it. The daemon also recovers pending work after a restart. If delivery was interrupted before it could be confirmed, the message stays visible for review so it isn’t automatically sent twice.

#### Choose a theme from ⌘K in Flash

Search for **Change theme** to browse colors and select a theme with the keyboard or mouse. Flash includes ten built-in themes and remembers the selection. Changing themes keeps unsent drafts and selections intact.

#### Follow turn progress above the Flash composer

Flash shows a short reasoning summary or progress caption above the input while a turn runs. Reasoning stays out of the conversation, including when you reopen a thread. A subtle sheen moves across the text until work pauses or finishes, and respects Reduce Motion. The terminal and Flash can now recognize headings that arrive across multiple streaming updates.

While you read earlier messages, a down arrow appears beside the composer in the bottom-right corner. Click it to return to the latest reply.

#### See which Flash threads need attention

Flash marks unread replies with a blue dot and shows **Needs approval** or **Needs answer** beside pending requests. Click a project indicator or press **⌘⇧U** to jump to the thread. Unread replies stay marked across restarts.

#### Recover closed drafts and edit queued messages in place

New project tabs start with the thread sidebar closed. Flash remembers each tab’s choice across restarts and preserves unsent text and attachments when you close a thread. Search for a draft, a bookmarked thread or a recent conversation with **⌘K**. Exact SSH aliases take priority over partial host matches.

Edit a queued message without losing its position. Save replaces the message and Cancel keeps the original. You can also revise earlier answers to questions. Approvals now require a deliberate choice.

Paste screenshots directly into the composer, scroll long drafts and undo edits. History controls open reliably in debug builds. Copy selections across distant messages, follow project file links and inspect full patches. Tool summaries distinguish failed operations from completed work.

## 0.7.17 (2026-12-13)

### Fixes

#### Antigravity models report thinking levels and accept images

Every Antigravity model now lists its own thinking levels (for example Gemini 4 Neon offers low through xhigh), not only the model agy last selected. Orchestrator models still report no effort setting. Antigravity turns now send attached images to agy as ACP image prompt blocks instead of rejecting them.

#### Show images in reloaded Antigravity sessions

agy's `session/load` replays only the text of past prompts. Reloaded Antigravity threads now restore the images agy stored for each prompt, reading only that session's own upload folder, and also accept ACP `image` replay blocks.

## 0.7.16 (2026-12-13)

### Fixes

#### Embed Cua Driver 0.75.4 in Roder on macOS

Local computer use no longer requires CuaDriver.app. Remove local `program` and `socket_path` settings and grant desktop permissions to the host running Roder. Remote Linux runner setup is unchanged.

## 0.7.15 (2026-12-13)

### Fixes

#### Slim down the Flash composer

Give the transcript more space, add native icon buttons with tooltips, and start or stop dictation from the composer. Keep the model and permission labels visible alongside the controls.

## 0.7.14 (2026-12-13)

### Fixes

#### Build the TUI independently of the app server

Move the shared client into `roder-app-client` so server-only changes no
longer require recompiling the TUI. Use `make install-fast` for incremental
local builds with less optimization. `make install` still builds for release.
Explicit `TuiApp` type annotations now require a client type, and remote
panel constructors take `Option<Arc<dyn RemoteHost>>`.

#### Refine the Flash composer and conversation view

Choose reasoning effort with a slider, switch models by family and review permission modes before applying one. Flash also clarifies workspace navigation, keeps your place when loading history, groups image previews and presents tool results with expandable details.

## 0.7.13 (2026-12-11)

### Fixes

- Include OpenAI and Google image providers in the base CLI. Require an explicit or configured provider instead of silently returning a transparent test pixel.

## 0.7.12 (2026-12-11)

### Fixes

#### Make it easier to open another workspace in Flash

Use the Open Folder button in the title bar or the File menu to choose a
folder and open it in a separate window. The native shortcut works from
focused controls, and Flash reports errors opening the folder picker or
launching the new workspace window.

## 0.7.11 (2026-12-11)

### Fixes

#### Replace older Astra entries with GPT-6.3 Astra

Offer GPT-6.3 Astra in the built-in OpenAI, Codex, and OpenRouter model
catalogs in place of older Astra entries. Keep retired Astra routes out of
discovered and cached model lists. New CLI setups using OpenAI or Codex also
select GPT-6.3 Astra.

## 0.7.10 (2026-12-10)

### Fixes

- Quit Roder Flash with Cmd+Q, and add a Quit item to its macOS application menu.

## 0.7.9 (2026-12-10)

### Fixes

- Integrate Flash tabs into the macOS title bar beside the native window controls, with rounded tabs and theme-matched chrome instead of a separate white header.
- Remove the token count beneath the Flash message composer.

## 0.7.8 (2026-12-10)

### Fixes

- Keep Flash tool groups open or closed as successive calls run and finish, instead of repeatedly collapsing and reopening the transcript.

## 0.7.7 (2026-12-10)

### Fixes

- Open the Flash model picker while models load, switch models without redundant catalog lookups, and add 120 ms transitions to the model, command, and tab pickers.

#### Install and update Flash remote servers over SSH

Flash supplies a verified app-server on first connection and stages updates for managed remote workspaces. Active clients, turns and queued work can finish before the daemon switches builds.

#### Switch between local and SSH threads in Roder Flash

Flash has numbered horizontal tabs, keyboard navigation, and a Command-K picker for open tabs, recent remote workspaces, and SSH host aliases. Remote tabs attach to persistent Roder daemons using OpenSSH and restore their conversations when reopened.

## 0.7.6 (2026-12-10)

### Fixes

- Start idle compaction one minute before estimated prompt-cache expiry

## 0.7.5 (2026-12-10)

### Fixes

#### Compact idle conversations before their prompt cache expires

Roder schedules one background compaction when the last request used more than 35% of the model's context window and the provider supplies a cache lifetime. Resuming work cancels the pending timer.

## 0.7.4 (2026-12-10)

### Fixes

#### Send large image batches in Flash

Flash and its persistent daemon now split large messages into WebSocket frames so image batches can be sent and reopened within the existing message size limit.

## 0.7.3 (2026-12-10)

### Fixes

#### Work with files, models and follow-ups in Roder Flash

Flash has a workspace sidebar, a centered conversation and a compact composer. Pick files, search available models and reasoning levels, queue a follow-up with Return, or steer the active turn. File snapshots survive client restarts.

## 0.7.2 (2026-12-10)

### Fixes

#### Simplify tool calls in Roder Flash

Group consecutive tool calls into a compact activity summary. Expand a call inline to see its command, arguments and output. Running and failed calls show their status in the transcript.

## 0.7.1 (2026-12-10)

### Fixes

#### Resume long conversations with inline images in Flash

Render visible transcript rows on demand, restore embedded images when paging or reopening a thread, and keep image attachments with saved drafts. Drag images into Flash, click an image to enlarge it, or drag it to another application.

## 0.7.0 (2026-12-10)

### Breaking Changes

#### Name the native GPUI workspace Roder Flash

Open Roder Flash with `roder flash`. The macOS release includes Roder Flash.app.

## 0.6.1 (2026-12-10)

### Features

- Add a native GPUI workspace with tabbed conversations and a persistent local app-server. Reattaching clients can recover outstanding questions and tool approvals.

## 0.6.0 (2026-12-10)

### Breaking Changes

#### Remove the experimental Zerolang integration

Roder no longer ships the `roder zerolang` command, `zerolang_*` tools,
`zerolang` Cargo feature, or `zero-coder-edits` distribution profile. The
standalone Zero compiler and existing project files are unchanged.

## 0.5.0 (2026-12-10)

### Breaking Changes

#### Remove Design Mode from Roder

The `design/*` app-server methods and notifications, `design_*` agent tools,
and `design` Cargo feature are no longer available. Existing user design
documents are left on disk.

## 0.4.51 (2026-12-09)

### Fixes

#### Keep one turn per thread when input races a finishing turn

`start_turn` now re-checks the thread under admission. It waits for a turn that has
already emitted its terminal event to tear down, then joins a turn that is still
running instead of starting a second concurrent turn. Late steers replayed after
a turn finishes go through the same path, so they join the turn the host just
started (with the host's model and settings) rather than spawning a parallel
turn on the finished turn's model.

## 0.4.50 (2026-12-09)

### Fixes

#### Report the context window size on native turn usage

Turn usage sums every model request in a turn, so clients sizing the context window from it
overcounted by the number of requests. The runtime now stamps each turn's usage with
`context_tokens`: the latest request's prompt plus output (or the summary size after native
compaction). Provider-reported `context_tokens`, such as Claude Code's, still take precedence.

## 0.4.49 (2026-12-09)

### Fixes

#### Preserve OpenRouter reasoning replay, session affinity, and WebSocket stale `previous_response_id` recovery

- Capture and replay `reasoning_details`, `reasoning_opaque`, and field-specific reasoning (`reasoning_content`, `reasoning`, `reasoning_text`) across all transcript orderings in `roder-ext-openai-chat-completions`, and add `ChatCompletionsRequestConfig::openrouter()` (`max_completion_tokens` + clamped `x-session-id` affinity).
- Emit clamped `x-session-id` from `OpenRouterDialect::conversation_id_header`, clear stale `previous_response_id` on fresh WebSocket connections, and recover from message-level stale `previous_response_id` rejections (including immediate socket close) in `roder-ext-openai-responses`.

## 0.4.48 (2026-12-09)

### Fixes

- Expose the `Auto (Frontier)` (`local:auto`) routing option by default in `roder app-server` and the TUI `/model` picker without requiring `--model auto` at startup, while keeping default thread selection manual unless `Auto` is selected.

## 0.4.47 (2026-12-09)

### Features

#### Add Claude Fable 5.2, task-aware Auto frontier routing, and provider fallback reliability fixes

- Add `claude-fable-5-2` (`anthropic`, `claude-code`) and `anthropic/claude-fable-5.2` (`openrouter`) to the model catalog, downgrade forced `tool_choice` to `auto` for Fable 5.2 in `roder-ext-anthropic`, and default `auto` baselines to `claude-fable-5-2` / `gpt-6.2-astra`.
- Add general-purpose task-domain affinity in `roder-ext-inference-router` (`general_engineering`, `scientific_and_mathematical`, `visual_and_spatial`, `cryptanalysis_and_low_level_security`) to select the strongest authenticated frontier model (`claude-fable-5-2` vs `gpt-6.2-astra`) for each workload.
- Raise the Claude Code CLI JSON stdout buffer ceiling to 64 MiB in `roder-ext-claude-code` so large tool responses and diffs never fail decoding at 1 MiB.
- Exclude an entire provider (rather than only a single model) on authentication/OAuth-expiry failures in `roder-core`, and append a continuation handoff message on mid-turn refusal/safety-interruption fallback so the fallback model completes the task end-to-end.

### Fixes

- Show the model display name and reasoning effort in the composer.

## 0.4.46 (2026-12-08)

### Features

#### Add zero-config Auto model mode with refusal fallback, Claude Code mid-turn vision, external MCP forwarding, and workspace index/event-stream fixes

- Add zero-config `auto` model mode (`--model auto`, `provider = "auto"`, `ModelSelectionMode::Auto` with `auto_frontier` routing) that ranks authenticated frontier models across providers and honors accurate read-only Codex/Claude auth detection.
- Add automatic mid-turn cross-provider fallback in `roder-core` on upstream safety interruptions, early policy refusals, and unrecoverable provider errors (pruning refused output tails and clamping reasoning effort cleanly to the fallback model).
- Enable `tool_result_image_input` on `ClaudeCodeEngine`, return `MCPContent::Image` blocks from the Roder SDK MCP server for image tool results, and allow `read_file` to return image attachments for PNG/JPEG/GIF/WebP files instead of failing UTF-8 decoding.
- Forward external MCP servers from `$RODER_CONFIG_DIR/mcp.json` and `<workspace>/.mcp.json` into `ClaudeCodeEngine` (Stdio, SSE, HTTP) and `roder-cli` (`roder-ext-mcp` streamable HTTP).
- Guard `roder-code-index` and `roder-search` against scanning `/` and virtual mounts (`/proc`, `/sys`, `/dev`, `/run`), and deduplicate `ToolExecution` `ItemStarted` / `ItemCompleted` notifications in `roder-app-server`.

### Fixes

#### Remove 1,024 tool-round ceiling, guard eval verification gate, and make `roder exec --json` streaming O(N)

- Allow turns in `roder-core` to continue without an upper round limit while tool calls succeed unless `reliability.max_model_calls_per_turn` or a turn deadline is explicitly configured.
- Skip `VerificationGateState` completion blocking when `verification_review` is absent from the active tool catalog so narrow `[tools].allowlist` configurations cannot deadlock eval turns.
- Emit incremental `delta` (omitting cumulative `text`) on `item.updated` events in `roder exec --json` and evict per-item buffers on `item/started` and `item/completed`, fixing O(N^2) JSONL log bloat and cross-round message concatenation on reused item IDs.

## 0.4.45 (2026-12-08)

### Fixes

#### Improve Responses/Codex fidelity, prompt cache isolation, and stdio throughput

- Add `TokenUsage::reasoning_tokens` (`output_tokens_details.reasoning_tokens`) and `RuntimeHints::prompt_cache_retention` to `roder-api` and wire them through `roder-ext-openai-responses` and `roder-ext-codex-backend`.
- Default OpenAI Responses function tools to `"strict": false`, map `ToolChoice::Any` to `"required"`, ensure `include: ["reasoning.encrypted_content"]`, propagate `prompt_cache_key` across subagents and `OpenAiDialect` (`thread_id` fallback), normalize Codex/GPT-6.2+ `stream_turn` instructions to leading `developer` messages, and add Codex HTTP `zstd` request compression, `session_id`, and sticky `x-codex-turn-state` capture/replay.
- Support `"response.done"` and graceful `"response.incomplete"` (`max_output_tokens` -> `Completed { stop_reason: Some("max_tokens") }`) in `roder-ext-openai-responses`, separate header timeout (`RODER_RESPONSES_HEADER_TIMEOUT_MS`) from SSE idle timeout, tune `roder-http-kit` pooled clients (`pool_max_idle_per_host(32)`, `tcp_nodelay(true)`), and coalesce stdio NDJSON stdout in `roder-cli`.

## 0.4.44 (2026-12-08)

### Features

#### Add first-party Amazon Bedrock provider (`roder-ext-bedrock`)

Add the `roder-ext-bedrock` extension to Roder's `base` extension set with
ConverseStream SSE/EventStream streaming, AWS SigV4 and bearer API key auth,
tool call support, prompt caching, and catalog registration.

## 0.4.43 (2026-12-08)

### Fixes

#### Make fullscreen shell commands and arguments easier to read

Wrap long commands, put simple command chains on separate lines, and show
remaining tool arguments without repeating the command in JSON. Press `o`
in the detail view to jump straight to output.

## 0.4.42 (2026-12-08)

### Fixes

#### Keep typing responsive in long terminal sessions

Reuse the transcript layout while editing, jump directly to the visible rows,
and update the changed tail during streaming. Scrolling and mouse targeting
continue to work past 65,535 transcript rows.

## 0.4.41 (2026-12-08)

### Fixes

#### Remind Roder to finish open todos before ending a turn

Continue with pending or in-progress todos instead of stopping at a next-step summary. Reminders are bounded when the checklist makes no progress, and active goals retain their normal continuation and stopping rules.

## 0.4.40 (2026-12-08)

### Fixes

#### Show readable shell activity in the timeline

Collapsed command rows summarize common reads, searches, and listings instead of displaying shell syntax and timestamps. Expand a row to inspect the original command and its output.

## 0.4.39 (2026-12-07)

### Fixes

- Disable nonessential Claude Code CLI background traffic and duplicate session-title side calls by default, and defer `git status` in entrypoint context planning until prompt tokens match workspace files.

## 0.4.38 (2026-12-07)

### Fixes

#### Propagate per-thread workspace cwd and enable ToolSearch in Claude Code provider

Pass the active thread workspace directory through `RuntimeHints` so `roder-ext-claude-code` loads project `CLAUDE.md` and `.claude/rules` from the thread's repository, enable Claude Code `ToolSearch` so MCP tool schemas load on demand instead of eagerly on every turn, render clean transcript text instead of Rust `Debug` structs, and require prompt or workspace signal before suggesting entrypoint files.

## 0.4.37 (2026-12-05)

### Fixes

#### Recover native compaction from oversized tool history

Retry rejected OpenAI and Codex compaction with smaller tool outputs without
rewriting the stored transcript. Long turns can compact again when they refill
the context window.

## 0.4.36 (2026-11-30)

### Fixes

#### Use Claude Code's model catalog and support effort selection and steering

List the models and effort levels reported by the installed CLI, including
Fable when available, and send in-turn text corrections from Roder's composer.

## 0.4.35 (2026-11-30)

### Fixes

- Skip unsupported plugin sources when refreshing and searching marketplaces

## 0.4.34 (2026-11-30)

### Fixes

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.4.33 (2026-11-30)

### Fixes

#### Speed up apply_patch on large files and patches

Match against borrowed lines, copy unchanged spans directly to the result, and avoid allocating temporary strings for Unicode punctuation matching. Parse complete patch payloads without buffering lines or cloning streaming previews. Patch matching and line-ending behavior are unchanged.

Build only the diff rows shown by the tool, while retaining full rollback patches. Avoid constructing throwaway file contents during preflight, copying file contents in successful moves, and redundant filesystem lookups during path validation.

#### Open transcript links with Ctrl-click or Cmd-click

Assistant Markdown links now open their destination with a modifier-click, even
when the displayed label differs from the URL. The TUI also emits native
terminal hyperlinks, so terminals can handle the gesture themselves.

## 0.4.32 (2026-11-29)

### Fixes

#### Fix Antigravity ACP timeouts and missing tool details

- Long-running Antigravity turns no longer time out after 10 minutes. Cancellation still times out after 30 seconds, and startup and control requests have more time to finish.
- Completed tool calls show up even when Antigravity sends no separate start event. Restored history recovers tool inputs when Antigravity provides them in a later update.
- Added app-server regression coverage for restoring idle status and recording the failure after a backend disconnect.

Antigravity is available in builds with the `antigravity` feature, not the stock Base binary.

## 0.4.31 (2026-11-29)

### Features

#### Use Pi as a Roder agent backend

Run the installed Pi coding agent through the TUI or app-server. Pi owns its
models, credentials, and tools; Roder exposes its streamed text and tool
output, usage, steering, and cancellation. Browse and resume Pi's saved
conversations in their original workspace. Attach inline images and answer Pi
extension dialogs without leaving Roder. Stream Pi's reasoning separately
from its answers, use Pi's native context compaction, and discover its
commands, templates, and skills in the slash-command picker. Saved threads
retain their Pi display names, images, and visible thinking. Pi turns require
Bypass mode. Copy or branch a saved Pi conversation without changing its
workspace or closing the original.
Rename the current Pi conversation without changing its prompt preview.
Inspect Pi's session totals and current context usage in the app-server.
Download Pi-generated HTML transcripts from the app-server or TUI.
App-server clients can also queue native Pi follow-ups within the active
turn. Clear Pi's pending input and recover the text as a draft, with or without interrupting the turn.
See live Pi queue counts without exposing unsent text in notifications.
Inspect or change Pi's native queue delivery modes from the TUI or app-server.
Configure Pi's automatic compaction and retry from the TUI or app-server.
Pi extension UI can also show notices, status, and widgets, set the title,
and suggest composer text without replacing a user draft.
Keep the app-server and TUI in sync when extensions change Pi's model or
thinking level. Reconnect a saved session after Pi disconnects without
leaving its previous turn or dialogs active.
Inspect Pi's native session tree through paginated entry metadata, and
cancel a provider retry without clearing Pi's queued input.
Use ephemeral Pi sessions without storing the conversation in Pi or
Roder's event journal.

### Fixes

- Long-running turns no longer stop after 512 model calls by default. Set `reliability.max_model_calls_per_turn` to opt into a ceiling. Tool failure limits are unchanged.

## 0.4.30 (2026-11-29)

### Fixes

- Ship session recovery, WebSocket compaction, turn handoff, and swarm coordination fixes in the CLI.

## 0.4.29 (2026-11-29)

### Fixes

#### Built-in backend menu, working keymap overrides, and RODER_THEME

The Ctrl+P **Agent backend** menu now lists only backends compiled into the running binary, so the released build no longer offers Antigravity and then fails to start it. `TuiApp::with_available_agent_backends` sets the list.

`[tui.keymap]` overrides now drive live key handling for `palette/open` (default Ctrl+K, previously misreported as Ctrl+P) and `mode/cycle` (Shift+Tab). Unknown action ids, actions that cannot be rebound yet, and unparseable keys are reported as startup warnings instead of being dropped silently.

Themes can be pinned with `RODER_THEME` (the misspelled `ROADER_THEME` still works) or with `[tui.theme] active` in `~/.roder/config.toml`, which was documented but never read.

Docs now distinguish the Ctrl+K command palette from the Ctrl+P menu and list only the `[speed_policy]` keys that exist.

## 0.4.28 (2026-11-28)

### Features

#### OpenCode-style composer and Bypass as the default mode

The prompt composer is now a borderless tinted surface with a thick mode-colored left bar and a mode/model info line under the input. Roder now starts in Bypass mode unless `[policy_modes].default` or `--mode` says otherwise; Bypass is shown unlabeled and in neutral colors, while the former "Default" mode is labeled "Approve" and colored as an alternate mode. The bypass startup warning is now opt-in via `warn_on_bypass = true`.

### Fixes

#### Keep Claude Code narration separate from tool calls

Claude Code turns now save each text block as its own assistant message, in
order between the turn's tool calls. Previously every narration line was merged
into one final message after all tool calls, so clients showed one run-on
paragraph. Text that streams after a completed message now opens a new item in
live updates and in saved history.

## 0.4.27 (2026-11-28)

### Fixes

#### Fix Claude Code prompts stalling on composer suggestions

Disable prompt suggestions only in Roder-managed Claude Code sessions so
placeholder text does not block new turns. Standalone Claude Code settings are
unchanged.

#### Copy Roder selections to the Rex client clipboard

Send mouse selections and `/copy` text through Rex to the clipboard on the device displaying the terminal.

## 0.4.26 (2026-11-28)

### Features

#### Run interactive Claude Code in the Roder conversation UI

Roder owns a hidden PTY and renders Claude Code's assistant text, tools,
permission requests, and supported questions in its ordinary chat UI.
Desktop clients use the same structured app-server conversation protocol.

Display Claude’s live working caption and token usage in Roder, and open its
native workflow and background subagent menus from slash commands.

## 0.4.25 (2026-11-28)

### Fixes

#### Keep the cua desktop tools in the released build

The cua desktop tools are back in the default `base` build, so
`[cua] enabled = true` works with the released binary again. They stay off
until that setting is on. A build without the `cua` feature now fails on
`[cua] enabled = true` instead of ignoring it.

## 0.4.24 (2026-11-28)

### Features

#### Choose Roder's extensions at build time

Each opt-in extension is now a Cargo feature on `roder` and
`roder-extension-host`. A build that leaves a feature off leaves that
extension out, along with its tools, providers and commands.

The default `base` build is what the released binary ships:

- Providers: OpenAI, Codex, Anthropic, Claude Code, Gemini, xAI, OpenRouter
  and roder.cloud.
- Core tools and extensions: plan mode, tasks, subagents, MCP,
  notifications, GitHub review, web search through Tavily, and the local and
  Docker runners.

The following are opt-in and no longer in the released binary:

- Providers: Vertex, OpenCode, Fireworks, Poolside, Cursor, Xiaomi MiMo,
  Kimi Code, Synthetic, DeepSeek and Hopper, plus the Antigravity backend.
- Tools: Zerolang, the `design_*` tools, Webwright, Jev, Chrome, browser-use
  and the desktop (cua) tools.
- Memory (including Honcho) and knowledge.
- Embeddings, image generation and speech.
- The Firecrawl, Parallel, Perplexity and Synthetic search backends.
- Hosted runners. `roder-dist-hosted` builds `base` plus the hosted runners.
- The MySQL and PostgreSQL session stores.

`--features full` builds everything. `make check-distributions` lints the
minimal, base and full builds. `roder-configure` now generates crates that
depend on `roder` with `default-features = false` and only the features
their profile needs.

The honcho memory backend, the MySQL and PostgreSQL session stores, an
explicit `web_search.provider` and `roder zerolang` fail with a "not built
into this Roder distribution" error when the build leaves them out.
`--browser-use` prints a warning instead.

API changes:

- `DefaultRegistryConfig::zerolang` takes `roder_config::ZerolangConfig`.
- The `SessionStoreConfig` Postgres and MySQL variants exist only with their
  features.
- The `design_*` tools moved from the built-in coding tools to
  `roder_tools::DesignToolsContributor`.

Starting the Codex app-server, the Antigravity CLI or the Zero binary now retries briefly when
the executable is still open for writing ("Text file busy"), as happens
right after it is updated in place. The retry is
`roder_api::spawn::spawn_retrying_busy`.

Other fixes:

- A config file Roder cannot read or parse now names its path in the error.
- `RedactedHttpError::body` is boxed.

### Fixes

#### Accept ordinary subagent task names

`spawn_agent` accepts names such as `Code Review` and `review-code` and returns a stable canonical path for follow-up messages.

## 0.4.23 (2026-11-28)

### Features

#### Add a durable message board for collaborating agents

Agents can share posts in team channels, claim and hand off work, and receive notices through the existing team mailbox. Pending child replies stay available when the receiving turn is interrupted.

## 0.4.22 (2026-11-28)

### Fixes

#### Claude Code sessions get only the Roder tools they need

Claude Code sessions now receive one copy of each core tool, under Claude Code's native name (`Bash`, `Read`, `Edit` and so on). Previously each also came with a second copy under its Roder name (`shell`, `read_file`, `edit`...).

They also no longer receive:

- Roder's browser tools (`chrome_*`, `jev_*`, `browser_use_*`, `webwright.*`). Claude Code has its own browser through Claude-in-Chrome, and the system prompt's browser routing section is dropped with them.
- The `zerolang_*`, `design_*`, `knowledge_*` and `memory_*` tools.
- The Codex-style `exec_command`, `unified_exec` and `write_stdin`, and `apply_patch` when `edit` is also offered. In the `patch` edit mode `apply_patch` is the only editing tool, so it stays.
- The `echo` and `media_generate_video` test tools.

Every tool schema is sent with every request. This cuts Roder's tool list in a Claude Code session from 117 tools to 35, and the schema text from about 76K characters to about 22K.

The browser routing guidance moved from `roder-core` to `roder_api::browser_routing` so providers can remove it.

## 0.4.21 (2026-11-27)

### Fixes

#### Claude Code sessions load only Roder's MCP tools

Claude Code sessions started by Roder now pass `--strict-mcp-config`, so the CLI no longer loads the user's own MCP servers and claude.ai connectors. Roder already denied those tools, but their schemas went into every request. With a few connectors set up, a one-line prompt cost about 160K input tokens; it now costs under 1K. Claude-in-Chrome still works.

## 0.4.20 (2026-11-27)

### Fixes

#### Claude Code context meter shows the context, not the turn's total spend

Claude Code runs its own agent loop, and its turn result sums the usage of
every API request in the turn. The TUI context meter read that sum, so a turn
with one tool call showed about twice the real context (209% of the window on
Claude Code Haiku).

- `TokenUsage` has a new optional `context_tokens` field: the prompt plus
  output of the step's latest model request. `TokenUsage::context_window_tokens()`
  returns it, or `total_tokens` when a provider does not set it.
- The Claude Code provider sets `context_tokens` on the turn's usage from the
  last request it saw. Turn and thread token totals still count every request.
- The TUI context meter and context breakdown use the latest request.
- Claude Haiku 5.5 (`claude-haiku-5-5`, direct and through Claude Code) and the
  Claude Code `haiku` alias now have a 1M token context window, up from 200K.
  Claude Haiku 4.5 stays at 200K.

## 0.4.19 (2026-11-27)

### Features

#### Switch agent backends from the Ctrl+P menu

The Ctrl+P menu has a new **Agent backend** entry for Roder, Codex, and
Antigravity. Choosing a different backend restarts Roder with
`--backend <id>`, keeping your other flags (such as `--yolo` and
`--config-dir`) and dropping the backend-specific `--model` and `resume`
selections.

## 0.4.18 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

## 0.4.17 (2026-11-27)

### Fixes

#### Report failed native turns as ACP prompt errors

Return a JSON-RPC internal error with native failure details instead of a
successful end-turn response when a provider or runtime turn fails.
Wait for native turn teardown before settling an ACP prompt so an immediate
follow-up cannot be steered into an already-finished turn.

## 0.4.16 (2026-11-27)

### Fixes

- Ship the Claude Code provider on `claude-code-sdk-rust` 0.5.1. Roder tools run as async SDK MCP tools. CLI conversation resets end session reuse. Interrupting a Claude Code turn now stops the `claude` child immediately.

## 0.4.15 (2026-11-27)

### Fixes

#### Keep Chrome pairing stable across Roder instances

Automatically assigned fallback ports on secondary Roder instances no longer
replace the saved browser-pairing endpoint. Explicitly pinned listeners retain
their existing endpoint-selection behavior.
Desktop browser tools identify an empty browser explicitly and create a real new
tab on CDP backends that support it. Electron's unsupported tab-creation response
now explains how to open the Browser pane or connect the Chrome extension.

## 0.4.14 (2026-11-27)

### Fixes

#### Cleaner tool rows in the TUI timeline

Ships the `roder-tui` tool-row update in the CLI: no raw JSON while tool
arguments stream in, unlabeled headline values, `apply_patch` file summaries,
and a right-hand column that shows each tool's own runtime (live while running),
aligned at a fixed width.

## 0.4.13 (2026-11-27)

### Fixes

#### Configure GPT and Codex context windows from TUI Settings

Use 500k-token default working context windows for GPT models that support
them. Add a persisted `model_context_window` preference with a numeric TUI
editor and reset-to-default action. Clamp each model's effective window to
its supported maximum and apply the same budget to context counters and
runtime compaction.

Rust integrators must rebuild against the updated Config, RuntimeConfig,
and settings response structs, which add the optional context-window
preference. Release their compatible reverse dependencies together.

#### Add GPT-6.2 Astra and Sol to model selection

Offer `gpt-6.2-astra` and `gpt-6.2-sol` in the OpenAI and Codex model
pickers with 500k-token default context windows, an 872k maximum matching
the local Codex catalog, and low through ultra reasoning. Keep existing
models and provider model defaults unchanged.

## 0.4.12 (2026-11-27)

### Features

#### Guided Antigravity installation and Google sign-in

Guide first-time Antigravity users through a TUI setup flow before starting a
conversation. Offer a verified, per-user managed runtime download when the CLI
is missing, show install progress, hand off to the official Google sign-in flow,
and verify account access before continuing. Noninteractive entry points never
install software or begin sign-in automatically.

Launch full-access Antigravity sessions with the official
`--dangerously-skip-permissions` option while preserving approval-enabled and
Plan modes.

#### Use Google Antigravity subscriptions through the official ACP runtime

Add `roder --backend antigravity` and subscription sign-in via the official
`agy acp` CLI. Discover models from the account, stream agent activity, and route
tool permissions through Roder without extracting tokens or falling back to
Gemini API-key billing. Make shared backend provider and approval labels work
with runtimes other than Codex.

## 0.4.11 (2026-11-26)

### Fixes

#### Keep prompts durable and thread history responsive

Record accepted prompts before interruptible execution and coordinate thread-list writes across processes. Bound hosted WebSocket backlogs, omit credentials from runner errors, and renew expired MCP sessions on the next request. Page terminal history on resume and preserve line endings when applying local and remote patches.

## 0.4.10 (2026-11-06)

### Fixes

#### When resuming after Stop or a runtime restart, represent unanswered previous

tool calls as unknown errors in inference context. Preserve the original
transcript and completed results, and tell the model not to repeat those calls.

## 0.4.9 (2026-11-06)

### Fixes

#### Clean up active Unix exec commands when the runtime shuts down

Keep ownership of detached command groups in their wait tasks so graceful app-server shutdown on macOS and Linux kills unfinished commands and their descendants. Commands that already finished normally retain any background processes they started. Windows gains direct-child cleanup on drop; descendant cleanup is not guaranteed there.

## 0.4.8 (2026-11-04)

### Features

#### Add Hopper inference provider

Adds a first-class `hopper` provider for [Hopper](https://withhopper.com) using
its OpenAI-compatible Chat Completions API at `https://api.withhopper.com/v1`,
with `HOPPER_API_KEY` auth and built-in models `deepseek-v4.1-flash-1017`
(default) and `deepseek-v4.1-flash-1017-abliterated`: 1M-token context, tool calls and
DeepSeek thinking-mode efforts from `none` to `max`.

### Fixes

#### Forward images through Chat Completions

Preserve user image URLs and inline base64 images in both Chat Completions
transports, and replay validated tool-result images after the complete batch
of tool responses in the shared streaming transport. Enable image input for
Hopper's built-in models.

`ChatMessage.content` is now a JSON value rather than a Rust string so it can
represent either text or multimodal content parts. Text-only wire messages
remain unchanged. Release compatible reverse dependencies together.

## 0.4.7 (2026-11-02)

### Features

#### Support native Chat Completions for custom inference providers

Custom endpoints can use Roder's native Rust Chat Completions transport with
`protocol = "chat_completions"`, including streaming answers and tool-call
round trips. Optional model IDs, deployed context-window limits, and tool-schema
allowlists make small-context endpoints easier to configure. Existing custom
Responses providers retain their defaults.

## 0.4.6 (2026-10-31)

### Fixes

#### Ship the fastbrowse browser improvements in the CLI

Include the Jev browser changes ported from fastbrowse in the distributed Roder
CLI: request-aware settle, faster installed snapshots, leaner decision
requests, cross-origin frame sessions with a deadline, downloads, self-clearing
interstitials, one text call per form, and a wider irreversible-action gate.

On the shared live corpus, false greens fell from 1 to 0 and decision cost fell
about 11%. MiniWoB++ successes rose from 83/96 to 87/96. The consult and light
recovery tiers stay off by default (`JEV_CONSULT_BELOW`, `JEV_LIGHT_RECOVERIES`).

## 0.4.5 (2026-10-30)

### Fixes

#### Ship browser research and bounded native recovery in the CLI

Include shared semantic browser observations, paginated document reads and
context limits, retained source evidence, and bounded navigation recovery in
the distributed Roder CLI. Research tasks can use an ordered requirements
checklist and return readable findings through the configured fallback.

Native Decisions research still has documented evaluation failures, including
one forbidden-write false success. Full fallback remains the production policy;
the smaller one-call rescue is an evaluation-only experiment.

## 0.4.4 (2026-10-29)

### Fixes

#### TUI renders markdown tables as aligned columns

Assistant markdown pipe tables now render as aligned grids with a header rule, instead of raw `|` rows. Tables that do not fit the transcript width fall back to labeled rows so wrapping does not smash the columns together.

## 0.4.3 (2026-10-28)

### Fixes

#### Prevent duplicate model history in Responses continuations

Keep completed streamed output when the terminal response omits its output
items. WebSocket continuations now account for reasoning, assistant messages,
and tool calls already held by the provider instead of resending them alongside
`previous_response_id`.

## 0.4.2 (2026-10-28)

### Fixes

#### Initialize discovery before agents use it

Build the tool and skill discovery catalog during CLI startup instead of waiting
for a discovery API request. Missing catalogs now return an actionable fallback,
and agents skip redundant discovery searches or retries when discovery is
unavailable. Catalog tools also honor the same config-directory precedence as
the catalog builder.

## 0.4.1 (2026-10-27)

### Fixes

#### Read thread history in bounded pages without loading complete snapshots

Add the read-only `thread/history/read` API with chronological item pages, opaque
exclusive cursors, item and byte budgets, and complete turn metadata. The local
JSONL store maintains a derived seek/projection index, allowing warm page reads
to deserialize only selected items instead of hydrating entire threads.

Index updates preserve streamed deltas and terminal outcomes. Older logs rebuild
the disposable index one committed record at a time. Unsupported stores report
their missing paging capability explicitly rather than silently loading full
snapshots. Generated method manifests expose the new API to SDK consumers.

## 0.4.0 (2026-10-27)

### Highlights

- Retain queued and steered prompts until admission is known. Retry rejected
  input without clearing later follow-ups, or explicitly discard it with
  `/retry discard`.
- Commit explicit and automatic compaction only after successful completion,
  preserving history on failures and retaining streamed output and eager tool
  results exactly once across replay and restart.
- Schedule independent reads safely around exclusive mutations while retaining
  approvals, authentication, and remote workspace fences.
- Configure native V2 compaction and hosted-web ceilings for custom
  Responses-compatible providers.
- Navigate original responses and code blocks with `/copy`, preserving source
  whitespace instead of copying terminal wrapping.
- Spawn coding agents in durable, Roder-owned worktrees with
  `workspace_isolation: "worktree"` and conservative explicit cleanup.
- Preview local attached, viewed, and generated images with bounded Kitty/Sixel
  rendering on supported terminals, with safe text fallbacks elsewhere.

### Breaking Changes

#### Release a coherent runtime API compatibility boundary

Adopt explicit shared-read/exclusive/coordinator scheduling, typed custom-provider
capabilities, and owned worktree metadata. Rust integrators must update
ToolExecutor implementations to execution_mode and initialize the new public
configuration and ownership fields.

Release the shared API's reverse dependency closure together so older consumers
cannot resolve patch-compatible packages that expose incompatible API types.
The CLI package also exports a Rust library, so its compatibility release is
0.4.0. Existing command-line use remains supported.

### Fixes

#### Commit compaction only after completion and configure custom Responses capabilities

Failed or interrupted native compaction no longer installs an incomplete history
boundary. Retries preserve original context while reported usage remains billable.
The same transaction boundary applies to automatic compaction in ordinary turns,
retaining subsequent messages and eager tool-call results exactly once on replay
and restart.

Custom Responses providers can opt into V2 remote compaction and cap hosted search
at cached results with typed provider capabilities, without changing omitted defaults.

## 0.3.26 (2026-10-26)

### Fixes

#### Add GPT-6.1 Terra and retire GPT-6 Sol

Expose `gpt-6.1-terra` with a 1M context window and standard prices of $1 / $0.05 / $5 per 1M tokens. The default GPT model is now `gpt-6.1-sol`. `gpt-6-sol` stays resolvable but is hidden from selectors.

## 0.3.25 (2026-10-26)

### Features

#### ACP session tools, controls, images and discovery

Support injected stdio and streamable HTTP MCP servers, image prompts, saved
session listing, model selection and durable session-specific permission modes.
Apply Paseo host instructions as thread developer instructions and restore
existing sessions with matching tool bindings. Close MCP connections on session
close and orderly CLI shutdown.

Native `thread/state` and `thread/set_mode` accept an optional `threadId` for
scoped mode access. Stdio MCP clients accept a working directory; HTTP MCP
clients expose explicit session shutdown.

## 0.3.24 (2026-10-26)

### Fixes

#### Render markdown links in the transcript

Assistant markdown now shows link labels instead of raw `[label](url)` syntax, and those destinations stay clickable.

## 0.3.23 (2026-10-26)

### Features

#### Schedule reminders and recurring follow-ups in the current thread

Agents can subscribe to named topics, schedule one-shot reminders or recurring
checks, inspect their next delivery, and stop watchers when the requested work
finishes. Follow-ups retain the conversation and wait until the thread is idle.
These subscriptions live in the running harness; durable independent schedules
remain available through app-server automations.

Fix Codex follow-up context roles and Cursor MCP integer arguments so scheduled
turns work through both live provider integrations.

## 0.3.22 (2026-10-26)

### Fixes

- Check the ACP agent's CLI version during Linux release verification so independently versioned app-server releases do not block CLI and npm publication.

## 0.3.21 (2026-10-25)

### Features

#### Support Codex browser authentication through ACP

Fresh ACP installations use Codex instead of mock inference. ACP clients can
request browser sign-in through `authenticate` when Codex is selected.
Configured providers and models remain in use.

ACP initialization reports the CLI release version.

### Fixes

#### Restore and close persistent ACP sessions

Support ACP load with history replay, resume without replay, and close with turn
drain and live resource release. Preserve persisted conversations and validate
their workspace when reconnecting. Add native thread/unload and cancel pending
permission callbacks during close.

#### Distribute Roder through npm

Package the native CLI as `@roderai/roder` and publish it automatically after versioned CLI releases pass installation checks on all supported targets.

## 0.3.20 (2026-10-25)

### Fixes

#### Support version probes without a terminal

`roder --version` and `roder -V` print the installed version before loading configuration or starting the terminal interface.

## 0.3.19 (2026-10-25)

### Fixes

#### Preserve token usage across subagent rounds, failures, and interruptions

Configured task agents now accumulate the final usage snapshot from each
inference round instead of reporting only the last round. Runtime turns count
cumulative stream snapshots once and retain observed input, output, cache-read,
cache-write, and service-tier information when a provider fails, a stream ends
with an error, a deadline stops the turn, or the user interrupts execution.

Interrupted turns carry their known usage through persisted history, app-server
notifications, and usage analytics. Thread usage metadata is written before
terminal notifications, and repeated terminal handling cannot charge it twice.
Active-turn native compaction is included once in the same terminal accounting.
Usage that a provider never reports cannot be reconstructed.

## 0.3.18 (2026-10-25)

### Fixes

#### Support GPT Image 2.5 Flare and Sunburst

Add both GPT Image 2.5 models to the image catalog and make Flare the default
OpenAI image model across generation, editing, provider discovery, and the TUI
image command. Preserve explicit selection of older image models. Cover both
2.5 models and all six quality levels with offline HTTP regression tests.

Document that the API-key provider uses separate API billing, while Codex's
public subscription interface does not yet expose a verifiable 2.5 selector.

## 0.3.17 (2026-10-23)

### Fixes

#### Restore Cursor tools, thread continuity, and current model selection

Cursor native and MCP tool calls now use policy-approved runtime results and
preserve thread context across turns. Remove retired Cursor model IDs from
discovery and caches, refresh Gemini 3.1 Pro, and add Gemini 4 Argon with its
supported reasoning settings.

## 0.3.16 (2026-10-22)

### Features

#### Configure OpenAI Ultrafast mode

Set `[providers.openai] service_tier = "ultrafast"` to request Ultrafast mode
by default. Explicit per-request service tiers take precedence. The setting
applies to the OpenAI API provider and is also passed through generated remote
app servers.

### Fixes

#### Set inference service tiers per thread or turn

Accept `serviceTier` on `thread/start` and `turn/start`, and add
`thread/set_service_tier` to update or clear the persisted thread default.
Turn overrides take precedence over thread settings and provider config.
Thread read/list expose the persisted tier, and conversation forks inherit it.
Both SDKs expose creation defaults, per-turn overrides, and a thread setter.

## 0.3.15 (2026-10-17)

### Fixes

#### Release semantic DOM browser decisions

Include the new semantic DOM browser evidence and opt-in native Decisions DOM
profile in the Roder CLI. DOM decisions retain safe viewport screenshots.

## 0.3.14 (2026-10-17)

### Fixes

#### Make model switching and follow-up turns more reliable

Ship the fixes for oversized history IDs and incompatible reasoning fields when
switching from SuperGrok to OpenAI or Codex. Avoid full-history loads during model
selection, show rejected follow-up requests, and retain failed input for `/retry`
instead of leaving users without feedback.

## 0.3.13 (2026-10-14)

### Fixes

#### Let hosts choose Roder's data folder and leave out memory, knowledge and the code index

`DefaultRegistryConfig` gains `data_dir`, which overrides the Roder directory for memory, knowledge, the code index and default threads, and `memory`, `knowledge` and `code_index` switches (all on by default). A host that embeds Roder on someone's machine can keep its runs out of that person's own Roder data and recall context. The new fields break exhaustive struct literals, so the host's dependents are released against it.

## 0.3.12 (2026-10-14)

### Fixes

#### Let providers judge request size and recognise OpenRouter context overflow

Responses requests are sent exactly as built: the 15 MB client-side budget (`RODER_RESPONSES_MAX_REQUEST_BYTES`) and its shedding of older tool images are removed, so history is never rewritten on the wire and the provider prompt cache stays valid. HTTP 413 maps to `RequestTooLarge`, and OpenRouter's over-long prompt error (HTTP 400 with only a "maximum context length" message) maps to `ContextWindowExceeded`, so the runtime compacts in response instead of failing the turn. The runtime now also recovers from a typed `RequestTooLarge` or `ContextWindowExceeded` failure whose message has no recognisable wording (for example an empty HTTP 413).

## 0.3.11 (2026-10-14)

### Fixes

#### Pin OpenRouter conversations to one provider for prompt caching

OpenRouter requests now always carry a sticky-routing key: the runtime prompt cache key, or the turn's thread id when none is set, sent as `prompt_cache_key` and as `session_id` (truncated to OpenRouter's 256-character limit). OpenRouter then routes every turn of a conversation to the same upstream provider from the first request instead of scattering early turns across cold caches.

## 0.3.10 (2026-10-14)

### Features

#### Configure OpenRouter provider routing and service tiers

OpenRouter requests now route by price by default (`provider.sort = "price"`). `[providers.openrouter.routing]` and per-model `[providers.openrouter.model_routing."<slug>"]` tables replace that default and are sent as OpenRouter's `provider` object, so a model can be pinned to specific upstream providers (`only = ["deepinfra/fp8"]`, `allow_fallbacks = false`), capped with `max_price`, or sorted by throughput or latency; `routing = {}` restores OpenRouter's load balancing. `[providers.openrouter] service_tier` (`flex`, `priority`, `ultrafast`) is sent as the request's service tier, and a per-request runtime service tier now reaches OpenRouter as well.

## 0.3.9 (2026-10-10)

### Fixes

#### Harden tool process groups and the tmux environment handoff

Follow-up to the TUI suspend fix.

- On unix, a `shell` command that times out or is cancelled, and an
  `exec_command` session that times out, now has its whole process group
  killed. Tool children run in their own session, so killing only the shell left
  everything it had started running. A command that finishes by itself leaves
  its background processes alone, unless they keep its output pipes open, in
  which case the command is still waiting and the timeout applies.
- Inside tmux, the launching environment is now handed to the respawned roder
  through a private `0600` file that a small `sh` wrapper sources and deletes,
  instead of `respawn-pane -e` arguments that any local user could read from the
  process list. Non-UTF-8 values are preserved, and a failed respawn no longer
  stops the TUI from starting.
- Removes an unused import from the OpenRouter catalog module.

## 0.3.8 (2026-10-10)

### Fixes

#### Refresh the OpenRouter model catalog and stop assuming server-side compaction

OpenRouter now ships 25 catalogued routes (Kimi K3, Claude 5.5 family, GPT-6.x,
Gemini 3.7/3.8 Flash, Grok 4.6/4.7, DeepSeek V4, Qwen 3.8, GLM 5.3, MiMo 2.6,
Mistral Large 4, Muse Spark) with the context windows, image support, and
reasoning efforts reported by the live `/models` listing. OpenRouter accepts
the OpenAI `context_management` field but does not compact server-side, so the
OpenRouter entries (including Grok 4.6, which previously claimed it) now compact
client-side at 90% of the window instead of overflowing. Routes that are only
discovered at runtime now offer reasoning efforts when OpenRouter reports that
they support reasoning.

#### Keep the launching environment when roder respawns itself inside tmux

Inside tmux, roder restarts its pane once to enable extended key reporting.
`tmux respawn-pane` starts the new process with the tmux server's environment,
not the environment roder was launched with, so anything exported only in the
launching shell (provider API keys such as `OPENROUTER_API_KEY`, direnv or mise
values) was silently dropped and the relaunched TUI reported its credentials as
missing. The respawn now passes the full environment through explicitly.

## 0.3.7 (2026-10-10)

### Features

#### Browser tools report honestly and stall less

Roder's browser features now tell the agent what actually happened and stop it from going in circles.

- **`browser_use`**: the action report comes first and is never cut off, page state is one line per element with an exact omitted count and an `offset`, dead clicks and stale indexes are errors, clicks on a native select are refused with a route that works, and a lost browser says so.
- **`chrome_*`**: results lead with the outcome and stay within a line budget; `chrome_select` works on Roder Desktop; native computer use returns what happened (dialogs, new tabs, HTTP errors), never loses the screenshot, and sends Cmd chords on a Mac page.
- **`jev_browse`**: an unusable decision reply is asked again and then falls back to the frontier model, a delete on a twin row is not repeated at low confidence, runs that go round in circles stop with a named cause, and handoffs are outcomes rather than failed tool calls.
- **Providers that cannot receive tool-result images** no longer get screenshot tools or an "attached" screenshot that never arrives.
- **Webwright** failed runs explain themselves and no longer outlive a timeout.
- A short hint tells the model which browser tool family to use when several are available.

## 0.3.6 (2026-10-09)

### Fixes

#### Run Linux release archives on Ubuntu 22.04 desktops

Build versioned and rolling Linux x86_64 and aarch64 archives in a pinned
Ubuntu 22.04 container on Ubuntu 24.04 hosts so they do
not require the newer GLIBC 2.38/2.39 symbols from an Ubuntu 24.04 build host.
Verify each Linux binary's GLIBC requirement, ACP startup and opt-in Cua tool
registration before packaging.

## 0.3.5 (2026-10-09)

### Added

Run native desktop applications and control browsers through Cua Driver on the
thread's configured computer. Enable `[cua] enabled = true` to expose 19 tools
for screenshots, application/window discovery, pointer and keyboard input,
Unicode value replacement, window management and browser interaction.

The Linux backend reuses the thread's Blaxel runner. The qualified XFCE/X11
workflow launches apps, navigates folders, drags files, creates and reopens
LibreOffice documents, and drives Chrome through native and semantic browser
controls. A loopback, read-only live viewer lets you watch the desktop while
Roder works. The explicit `local-macos` backend uses the signed CuaDriver app;
macOS desktop control is qualified on Apple Silicon.

Browser tools bind to an exact native window and tab, return semantic refs and
real screenshots, navigate pages, click, type Unicode, and end the attachment.
Existing-profile attachment is disabled by default and requires both explicit
Roder configuration and an independent Cua daemon grant. The qualified Chrome
example uses a synthetic login created inside its disposable Linux sandbox.

Roder retains normal approvals, Plan-mode observation, thread/runner isolation
and image replay. Fresh observations are required after actions; stale refs
are rejected and uncertain input is never replayed.

### Notes

Provision a graphical session with the pinned Cua Driver 0.34.0 before enabling
the extension. Durable Linux deployments should pin their provisioned image.
Wayland, personal browser accounts and macOS browser attachment remain
unqualified. The X11 Chrome test includes native UI recovery after a setup
refusal; it does not establish unattended one-call browser setup.

[Setup and tool reference](../../docs/cua-computer-use.md) ·
[Reproducible Linux fixture and live viewer](../../examples/cua-linux/README.md) ·
[Validation evidence and limitations](../../docs/cua-validation.md).

## 0.3.4 (2026-10-09)

### Fixes

#### Use OpenAI Decisions as an alternative browser decision backend

Set JEV_DECISION_PROVIDER=openai to select browser actions with the Decisions
API using an OpenAI API key. Keep the shared Chrome session, text helper,
action validation, approval policy, and optional irreversible-action gate.

Expose screenshot-based selection among host-supplied native computer action
batches, with a blocked outcome and normal host-owned permissions. Add strict
live browser and computer evals and register the backend's environment settings
in distribution metadata.

Resolve single-target choices locally because the live Decisions API requires
at least two choices. Validate authenticated browser tasks and screenshot-based
native computer execution against the live endpoint.

Add a reproducible paired live Decisions/Jev browser benchmark with alternating
provider order, repeated outcome grading, latency, and provider-reported usage.

Use Decisions-specific browser questions, action-effect context and fresh viewport
images, with a text-only option and screenshot suppression around recognized
secrets. Preserve per-question refusals, stopping only when a required selection
is refused and keeping safety checks closed. Add controlled optimization variants,
wire-level diagnostics and held-out browser fixtures.

Improve Jev's text evidence with native form ownership, disabled controls and
concise contextual history. Add staged-workflow guidance and a reproducible
Jev prompt hill-climb with compound development fixtures, sealed holdout tasks,
side-effect grading, negative browser traces and candidate-order stress probes.

Keep screenshot suppression across calls after short secret input and continue with text evidence if optional capture fails. Scrub secret echoes from form and disabled-control metadata.

## 0.3.3 (2026-10-08)

### Fixes

#### Report context size after routed compaction

Complete context assembly after the selected provider compacts the first
inference request, so clients receive the size of the compacted prompt.

#### Preserve native compaction across OAuth and routed turns

Codex OAuth sessions require provider-owned compaction. Defer automatic
compaction until routing selects the provider, and keep local fallback available
for custom Responses providers that do not implement OpenAI native compaction.

#### Keep OpenAI Responses compaction provider-owned

Use OpenAI native compaction for automatic, manual, and context-limit recovery,
including models absent from the local catalog. API-key and Codex subscription
requests both use the streamed `compaction_trigger` strategy on Responses.
Preserve the full input window and encrypted boundary with retained messages;
clear parent-turn output constraints during compaction. Propagate native failures
instead of replacing conversation state with Roder text summaries.

## 0.3.2 (2026-10-07)

### Fixes

#### Align autonomous goals with Codex and Full Access

Ship corrected goal lifecycle, budgets, usage accounting, continuation context,
and fork snapshots. Goals honor the selected permission mode; Full Access
automatically permits ordinary approval requests while preserving explicit
denials and restricted child permissions.

## 0.3.1 (2026-10-03)

### Fixes

#### Add tenant-scoped runtime ownership leases with database-clock expiry and monotonic generations. Expired and superseded owners cannot renew or release a replacement owner. Fence session, checkpoint, event, and artifact writes within owner-locked transactions; unbound handles cannot write once ownership is enabled for a tenant. Add an optional monotonic runtime execution lease: reject turn/tool admission after loss, recheck after approval waits, and close hosted sockets instead of delivering stale-owner notifications. Add bounded host-backed renewal supervision that revokes authority and drains local work on loss or uncertainty. Already dispatched external actions still require host-level reconciliation after a crash.

Add one-hop authenticated owner forwarding and discard revoked cached runtimes so reconnects can resolve ownership again. Hosts must supply a trusted owner endpoint and shared replica authentication/policy.

Add idle owner sealing that waits for admitted turns, tool futures, and cleanup without cancellation, followed by bounded durable release. Hosts must stop new inbound work and only treat confirmed release as a handoff receipt.

Add replica pool drain admission and release polling. Preserve active-work recovery messages, reject new work, keep readiness separate from liveness, and retain failed release receipts. Count forwarded sockets so an empty local runtime pool cannot falsely report a fully drained replica.

Expose an optional, bounded same-port HTTP lifecycle handler for host-authenticated rollout commands. Update the hosted distribution to leave it disabled by default.

Drain forwarded sockets through an authenticated owner registration without consuming repeated user request-rate tokens. Preserve active browser results, release only idle owners, cancel registrations on rollback, and reconnect read-only subscriptions without retiring their owner.

Update dependent distributions and the TUI for the breaking hosted options, session-store configuration, and MySQL configuration module APIs.

## 0.3.0 (2026-10-03)

### Breaking Changes

#### Bind hosted external tools to one authenticated connection

Hosted external tool threads require an executor binding before a turn starts.
Only that connection receives execution requests and may resolve them with the
current lease and turn. Disconnect, unbind, and takeover terminate pending
requests. Metadata readback supports recovery without replaying effects.
The TypeScript SDK adds a generic executor helper with cancellation and duplicate
request suppression for hosts that own their existing notification loop.

Custom TypeScript transports expose a synchronous closedSignal so executor callbacks abort immediately on transport loss. The unused local startupTimeoutMs option is removed.

Release the reverse dependency closure together so registry builds share the new protocol and core types.

## 0.2.3 (2026-10-01)

### Fixes

#### Validate native browser registration and recover failed input cleanup

Declare the native computer tool in Chrome's extension manifest, reserve its
name from external function tools, and reconcile cancelled cached sessions.
Retry failed input releases before reusing a session and attempt all key, mouse,
and screenshot-mask cleanup independently. Scrub overlapping secrets and every
nested element observation. Reject malformed Desktop origin and tab settings,
check origin scope before resolving targets, and disable arbitrary eval under
an origin ceiling. Honor the configured eval provider endpoint, validate native
compaction, preserve generic image-reopen guidance, and accept documented empty
Jev completion conditions and sparse serialized controls.

#### Browser computer use and native OpenAI actions

Ship the browser observation, input, cancellation, and completion fixes in the
Roder CLI, along with the native OpenAI Responses computer tool for explicitly
bound Chrome sessions.

## 0.2.2 (2026-09-29)

### Features

#### Add browser-use as an opt-in browser provider over stdio MCP

`roder --browser-use` or `[browser_use] enabled = true` exposes the open-source
browser-use local MCP server as `browser_use_*` tools. Roder launches it with
`uvx --from 'browser-use[cli]==0.13.10' browser-use --mcp` on the first call,
with a visible browser by default (`headless = true` to hide it), an
allowlisted environment, and only the OpenAI/Anthropic keys Roder already
holds, which are scrubbed from every result and error. Clicks and typing ask
for approval in default mode, the autonomous agent tool asks in default and
accept-all mode, and plan mode denies both. Page content is labeled untrusted.

`roder-ext-mcp` gains `McpStdioClient`, a stdio transport that runs the
server in its own process group, answers server pings, keeps a redacted
stderr tail for errors, and stops the whole group (including a browser the
server started) on shutdown, on drop, and, through a pid guard, when Roder
dies.

### Fixes

#### When Jev cannot progress, Roder's full browser tools go on in the same tab

Jev acts only on the controls its snapshot offers, with a small action
vocabulary. When a run ends because of that (the model answered BLOCKED,
three steps changed nothing, its targets stayed covered, the page offered
nothing Jev can act on, or its budget ran out), Roder now falls back to its
own direct CDP tools on the same tab, with its cookies and page state, as
`JEV_FALLBACK` says:

- `auto` (default): `jev_browse` runs a bounded loop driven by the session's
  model (or `JEV_FALLBACK_MODEL`, at `JEV_FALLBACK_REASONING`, default low)
  with look, screenshot, click at a ref or x/y, hover, drag, type, any key,
  scroll, select, navigate and wait, and returns one result: the call's end
  state, Jev's own status as `jev_status`, and `drivers` with each driver's
  steps, model calls, time and tokens. `JEV_FALLBACK_MAX_STEPS`,
  `JEV_FALLBACK_MAX_SECONDS` and `JEV_FALLBACK_MAX_TOKENS` bound it.
- `handover`: the result tells the caller the full tools work on this same
  tab, names them (`jev_tab_*`) and the tab, and says where Jev stopped.
  `auto` hands over too when no model can drive it or it also fails.
- `off`: Jev's result as before.

It never runs after `needs_input`, `needs_confirmation`, `access_denied` or a
page that did not load, and it inherits Jev's rules: the allowed origins, the
irreversible-action gate (stricter, with no model to clear a shortlisted
control, and stopping any press into another site's frame), approvals and
policy modes, cookie banners refused but never accepted (untouched with
refusal off), a covered control never pressed (by a click or by Enter or
Space while it has focus), secrets never read and reported as `[secret]`,
screenshots with filled secret fields blacked out and withheld while a typed
secret shows, and page content marked untrusted.

The `jev_tab_*` tools are registered with `jev_browse` and drive only the
thread's Jev tab, under the session's lock. `roder-ext-chrome` makes its
direct CDP toolset public as `roder_ext_chrome::direct` (a `DirectSession` on
a tab by endpoint and target id, a `DirectGuard` for the owner's rules,
`direct_tools` to bind it as model-facing tools, and the shared `devtools`
helpers Jev's own connection now uses); Roder Desktop's integrated browser
fallback goes through the same client and gains a screenshot.

Jev also uncovers a covered target before giving up: Escape, the covering
layer's own close control, or a press outside it, then the action goes ahead
in the same step. Escape and Enter are sent without a native key code, which
on macOS made Escape open Chrome's "About Chrome" page from a shown tab.

Breaking: `JevExtension` is a struct (`JevExtension::new()`,
`with_inference_engines`); `JevToolContributor::new(engines)`;
`JevActOutcome` and `JevActionRecord` gain `uncovered`; `JevRunResult` gains
`stop_cause` (the new `JevStopCause`).

#### Jev results show the page, and Jev reports access blocks and reads widget frames

The model only ever reads a tool result's text, and `jev_browse` used to give
it one line ("done at <url> (3 actions)"). The text is now a bounded digest
of the call, at most 8,000 characters and 120 lines:

- A header with the status, the session call and tab, today's date, time and
  time zone, the page's address, title and HTTP status (marked
  page-supplied), the outcome and what to do next. After `done` the caller is
  told to check the page against the goal, how to continue with `url ""`, and
  not to sign in, reserve, pay or send personal details unless the user asked.
- The session's tabs, totals and earlier calls.
- Between marker lines that say it is untrusted: why Jev stopped, each step
  with the section its control sat in and its effect, the text of frames Jev
  read, the headings, the page text, and the options Jev can act on, grouped
  by the card or section they sit in.

The result's data gains `controls`, `page` (`http_status`, `headings`,
`frames`) and each step's `effect` and `context`. `JevActionRecord` gains a
`context` field; `JevControl`, `JevPageFacts` and `JevFrameText` are new
public types, and `JevBrowser` gains a default `describe` method.
`JEV_SESSION_LOG=<dir>` appends one JSON line per call for grading.

Jev also looks before it decides:

- A site that refuses automated access (HTTP 401, 403 or 429 with a refusal
  page, a challenge address, or an "Access Denied" page with nothing to act
  on) ends the call with the new status `access_denied` before any decision,
  with the evidence. Jev only reports it and never tries to get around it.
- A first observation that shows nothing yet is read again for up to about
  2.6 s, and a BLOCKED about a blank page is checked once, at no decision's
  cost.
- The text of up to two large, visible frames of another origin (a booking
  widget) is read into the page text and the result; their controls are not
  offered. `JEV_FRAME_TEXT=0` turns this off.

#### Jev keeps one browser session per thread

`jev_browse` calls on one Roder thread now share a session: the first call
opens a tab, and later calls go on in that tab from where the last one
stopped instead of opening a new tab each time.

- `url` is optional: `""` continues on the tab's page without reloading; a url
  loads in the same tab (after its new document commits) and is not reloaded
  when the tab is already there. A new `tab` argument takes `current`
  (default), `new`, `reset` or `close`. At most three tabs stay open; tabs an
  action opens are kept; tabs are no longer closed at the end of a call,
  background ones included.
- The per-call `allowed_origins` argument is removed. A call may go to any
  origin unless the operator sets `JEV_ALLOWED_ORIGINS`. `null`, `""` and `[]`
  mean "not given" for every optional argument.
- A session keeps its last eight calls, running totals, typed secrets (still
  scrubbed from later page reads) and resolved models; each result's text
  names the tab and how the call came to be on it, the tabs open, the totals,
  earlier calls and how to continue, and `data.session` holds the same. The
  tool description states today's date and time zone.
- A closed or moved tab is reported and recovered; overlapping calls on one
  thread wait for each other (or return `busy`); idle sessions close after
  `JEV_SESSION_IDLE_SECS` (default 1200), and a per-process ledger lets a
  later process close the tabs of one that died.
- The approval names the thread's tab and where Jev works in it; `tab:
  "close"` is allowed in every policy mode.
- `JevRunResult` gains a crate-private field, so it can no longer be built
  outside the crate.

## 0.2.1 (2026-09-28)

### Fixes

#### Harden Jev's browsing: settling, reach, twin context and retries

Jev now owns its in-page scripts, prompts and fixtures, and diverges from
upstream Jev Ultrafast on purpose (the crate README lists every divergence).
Still one decision round trip per step.

- Reads wait for the page to go quiet (200 ms without mutation or input, no
  visible loading indicator, capped at 2.5 s) instead of two animation frames.
- Controls above and below the viewport that a scroll can reach are offered as
  `offscreen`; lists keep their pagers under the action caps; `act.js` scrolls
  to its target, hit-tests five points and reports a covered target as the new
  `Covered` error, which counts towards the stall rule.
- Controls that read alike carry a `context` naming their card, row, section or
  table column.
- Controls cut off by a collapsed or `overflow: clip` ancestor are no longer
  offered.
- DONE straight after a covered attempt ends blocked, and an unsure repeat of
  the click that just took effect ends done without clicking again.
- The decision and text-helper transports reuse one client, retry transient
  failures with backoff and `retry-after`, resend a possibly billed request at
  most once, and never retry past the run's deadline.
- A run that stops early says why: new statuses `budget_exceeded`,
  `timed_out`, `needs_input`, `unavailable` and `error` replace the `ready`
  such runs used to report, and the tool result adds a `next_step` hint for
  every status but `done`.
- `timeout_seconds` now covers the whole task, including starting Chrome and
  loading the page, and is cut to the host's remaining tool deadline; a setup
  phase that runs out ends `timed_out` naming the phase.
- A start page that fails to load is retried on transient `net::ERR_…` errors,
  then ends `blocked` ("could not load (…)") without a decision. Jev's tab is
  closed on every failure after it was created, including Chrome's error
  pages, which used to leak.
- `JEV_CDP_URL` attaches to a browser by http(s) address or ws(s) websocket;
  the tool result shows a non-loopback endpoint only as scheme and host.
- The start URL must be an http(s) URL with a host.
- Snapshot names skip script and style text, `aria-labelledby` resolves in a
  shadow root first, and hydrating `aria-disabled` to `"false"` no longer
  makes a decision stale.
- JavaScript dialogs no longer stall a run for 30 s: alerts and
  `beforeunload` are accepted, confirms and prompts dismissed, each is
  reported before the next observation's page text and on the step before
  it, and a run left `blocked` by a dismissed confirm says so.
- A click or fill moves the pointer first and presses only once the
  unchanged target stays under it (for up to 1 s), so hover handlers run and
  a layout shift cannot redirect the press; about 30 ms per click.
- After a fill into a field that offers suggestions, or a click on a control
  that announced a popup, the settle waits up to 1.2 s for the options or the
  popup.
- Fills select by script instead of the select-all accelerator, follow focus
  to an editor the click opened, verify the text stayed, type once more into
  an editor that took focus late, and set native date and time inputs to
  their ISO value; about 150 ms per fill. A fill or select the page refuses
  is recorded on the step, not an error.
- Styled checkboxes and radios are offered through their label, and anchors
  without `href` that handle clicks as buttons.
- The decision request's state and the text helper's field context carry
  today's date, and a native date field's ISO format.
- A foreground task's tab is shown when it is created rather than after the
  first observation.
- Breaking: `JevBrowser::act` returns the new `JevActOutcome`; observations
  may carry `dialogs` (new `JevDialog`); `JevActionRecord` gains `refused`
  and `dialogs`; `JevBrowser::activate` and `JevEngine::activate` are
  removed.
- Breaking: `JevActionRecord` gains `covered` and `target_confidence`;
  `JevDecision` gains `target_confidence`, `model` and `call_confidence()`;
  `JevDecisionRecord` gains `target_confidence` and `model`.
- Breaking: `JevStatus` is `#[non_exhaustive]`, serializes in snake case, and
  gains `BudgetExceeded`, `TimedOut`, `NeedsInput`, `Unavailable` and `Error`;
  runs that ended on a budget, timeout, missing value or provider failure no
  longer report `Ready` (or `Blocked` for the action budget). New public
  `JevStop` error carries a status out of a decision client, transport or
  text resolver.
- Breaking: `BU_CDP_URL` and `BU_CDP_WS` are no longer read (they never
  worked); set `JEV_CDP_URL` instead.
- Elements with a click listener (read with DevTools' `getEventListeners`),
  an `onclick` handler, a `tabindex` or a pointer cursor are offered as
  buttons, or as options in a floating list, unless they sit inside a control,
  cover more than a third of the viewport or only wrap other controls; an
  unnamed one is named by its picture's file. MiniWoB++ went from 200 to 357
  of 645 episodes over all the changes below, 36 tasks became expressible,
  and a 28,600-element page's snapshot went from 58 ms to about 130 ms.
- Fields are never named by their own content; an unlabelled one is named by
  the short text beside it (a label with no `for`, a header cell in its row).
  Text fields carry `input_type` (withheld from the decision model for native
  date inputs), their values are page text (never a password's), a select
  offers its current option, and text a scroll box hides is not page text.
- The text helper is told the field's `context` and kind and the other
  fields' values (`other_fields`).
- Boxes that scroll on their own are offered as `SCROLL_REGION_DOWN` and
  `SCROLL_REGION_UP` targets with a `scrolled` position; `PRESS_ENTER` in the
  field Jev typed into and a `PRESS_ESCAPE` control are offered while useful
  (the current model has not chosen either).
- Twin contexts read short rows whole and name unnamed grid cells by row and
  column.
- A multi-line value typed into a single-line input is no longer reported as
  refused.
- Controls in open shadow roots and same-origin iframes are observed, named,
  read as page text and hit-tested where they are drawn (through
  `shadowRoot.elementFromPoint` and frame coordinate mapping); closed shadow
  roots and cross-origin frames are still out of reach.
- A tab opened by an action (`target="_blank"`, `window.open`) is followed:
  Jev adopts it, reads it from then on and records `opened_tab` on the step;
  every tab Jev owns is closed with the page.
- Each step records `effect`, what it visibly did, next to `page_changed`
  (not sent to the decision model yet).
- `JEV_ALLOWED_ORIGINS`, narrowed by a call's new `allowed_origins`, ends a
  run `blocked` on a page outside it and is named in the approval request;
  `JEV_MAX_ACTIONS` sets the action budget and `JEV_MAX_SECONDS` caps
  `timeout_seconds`. The result carries summed decision and text `usage`
  (`"unknown"` where a provider did not report a count).
- Chrome is found through its profile's `DevToolsActivePort` after the port
  probe and launched with `--remote-debugging-port=0`; a Chrome that exits
  fails at once, its stderr goes to `jev-chrome/chrome-stderr.log`, the
  750 ms startup pause is gone, and a profile Roder creates starts with the
  password manager off.
- Breaking: `JevRunResult` gains `usage` (new `JevUsage`, `JevCallUsage`,
  `JevTokenCount`); `JevActionRecord` gains `opened_tab` and `effect`;
  `JevEngineConfig` gains `with_max_actions`, `with_max_duration` and
  `with_scope` (new `JevOriginScope`); observations may carry `opened_tab`.
  Code that builds these structs with literals must add the fields.
- Breaking: a Chrome Roder starts no longer listens on 9222 (or
  `JEV_CDP_PORT`) but on a port it picks, advertised in the profile's
  `DevToolsActivePort`.
- Launches on Jev's Chrome profile are serialised (a process-wide lock and a
  lock file beside the profile) and never delete `DevToolsActivePort`: a
  launch that hands off to a Chrome already running on the profile uses that
  Chrome, and parallel tasks start one Chrome.
- An http(s) `JEV_CDP_URL` with a path or query is looked up at
  `<path>/json/version?<query>`; DevTools messages holding half an emoji no
  longer fail to decode.
- A fill whose press navigated is recorded as a refused step; a tab an action
  opened becomes current only once its setup succeeds; closing a tab Chrome
  already dropped succeeds; a deadline during the new tab's attach closes it;
  500, 504 and 524 are resent at most once; a huge `JEV_MAX_ACTIONS` no
  longer overflows.
- Billed calls whose answer could not be used (a decision that failed
  validation, a text helper reply without a value) count in `usage` and
  `model_calls` (new public `JevBilled`).
- Effects no longer pair controls by node id across a navigation or tab.
- The snapshot reaches controls in an app shell's scrolling pane,
  `display: contents` links and text, a transparent native select, text
  directly in a shadow root and slotted text in place; an icon element drawn
  in a shadow root inside a button no longer becomes a phantom control that
  covers the button; `tabindex` alone no longer makes a slider, tab panel or
  code block a button; editable boxes and ARIA text boxes are not named by
  their content; masked secrets (`-webkit-text-security`, password or
  one-time-code autocomplete) are secret fields like passwords; a select's options
  count once against the action caps; strings are cut on whole characters.
- A suggestion list still showing the last query's options is waited past;
  a field that formats typed text (a phone mask) or normalises a datetime is
  no longer refused; page scrolls move the page, not the scroller under a
  fixed point.
- The tool no longer tells callers to put credentials in the goal.
- Adds scripted agent-loop tests, a real-Chrome fixture harness and a
  40-task end-to-end eval corpus with a keyless tier and an opt-in live tier.
  `JEV_REQUIRE_CHROME=1` (or `CI`) makes the Chrome-backed tests fail rather
  than skip when no Chrome is found.
- Opt-in irreversible-action gate, off by default (`JEV_CONFIRM_IRREVERSIBLE=1`
  or `JevEngineConfig::with_irreversible_gate`): the same decision request
  also asks a Noul about each Enter and each click whose label names a
  commitment (at most 8), and a run whose chosen action may not be undone
  (P above 0.5, or no valid answer) ends with the new status
  `needs_confirmation`, nothing dispatched, unless the call sets the new
  `authorize_irreversible` argument and the decision's call confidence is at
  least 0.90. A call that sets `authorize_irreversible` needs approval even in
  accept-all mode. Thresholds and question shape are fastbrowse's and
  unvalidated against the hosted model. With the gate off the decision
  request is unchanged.
- Cookie-banner refusal, on by default (`JEV_REFUSE_COOKIE_BANNERS=0` or
  `JevEngineConfig::with_cookie_banner_refusal(false)` turns it off): Roder
  now bundles DuckDuckGo's autoconsent 16.40.0 (MPL-2.0, unmodified, with its
  licence; SHA-256 pinned by a test; notice in
  `third-party/duckduckgo-autoconsent/`), injected into every document of
  every tab Jev owns, adopted tabs included, before it loads, in its own
  opt-out mode, with its heuristics held to refusing (its own `tier2`
  default also presses a lone "Accept" or "OK"). Jev's own `consent.js` stays as the fallback for banners
  autoconsent does not know, clicking an unambiguous banner's reject button
  once per document, never an accept or settings button. They never both act
  on one document: Jev waits for an opt-out autoconsent is running, and the
  fallback clears autoconsent's action when it clicks. Either refusal is
  recorded as a `cookie_banner` step with no model call. Injecting it costs
  about 30 to 55 ms more to open a small page and 70 to 135 ms on a large
  one, 0 to 70 ms on the first read, and makes the `roder` binary 445,824
  bytes larger.
  The crate's licence expression is now `MIT AND MPL-2.0`.
- Password and one-time-code fields can be typed into: they are offered as
  fills with `input_type` `password` or `one-time-code` and `filled`, never
  read (not their value, page text, guard, effects or the text helper's
  other fields), the fill check for them runs in the page and returns only a
  boolean, and what Jev types there is recorded as `[secret]` everywhere and
  scrubbed from what the page later shows. The text helper types a password
  or code only when the goal holds it word for word; otherwise the run ends
  `needs_input` naming the field. A `needs_input` from the text helper or a
  missing text model now names the field. The tool description and docs say
  plainly that a secret in the goal goes to the hosted decision service, the
  text model and the transcript, and that a `JevTextValueResolver` avoids
  that. MiniWoB++'s `enter-password`, `login-user` and `login-user-popup`
  are labelled supported (not yet run).
- The text helper writes with GPT-6 Sol (`gpt-6-sol`) at low reasoning
  effort whenever Roder holds a ChatGPT/Codex sign-in, ahead of the calling
  turn's model and the fallback providers, over the Responses API: the
  request is built by `roder-ext-openai-responses`, the reply held to a
  strict JSON schema for `{"text": string | null}` and then to the same
  checks as before, the token taken (and refreshed) from `roder-codex-auth`,
  and a 401 sent once more only when the stored token changed meanwhile.
  `JEV_TEXT_MODEL` alone now picks a catalog model through the provider that
  serves it (`deepseek-chat` forces DeepSeek), and the new
  `JEV_TEXT_MODEL_REASONING` (`none`, `low`, `medium`, `high`) sets the
  effort on either path; an explicit model or effort Roder cannot serve
  fails the call instead of being substituted. A default GPT-6 Sol choice
  whose stored sign-in cannot produce a usable token (refresh refused,
  expired, or its token refused with 401) falls back for the rest of the run
  to the turn's model or the provider list, and says so. The tool result's
  `text_model` names the model that actually wrote values, gains `effort`
  and, for such a stand-in, a `note`; its source may be `codex`. Provider
  rejections (any 4xx but 401) now carry their trimmed body.
- The live eval tier with `JEV_EVAL_TEXT=model` gives secret fields the
  task's own values, as a supervisor's resolver would, and records each text
  call's latency, usage and outcome in the row; `one_time_code_missing`
  accepts `blocked` as well as `needs_input` live (nothing typed or posted
  either way), and task `status` may list several statuses.
- Breaking: `JevStatus` gains `NeedsConfirmation`; `JevDecision` and
  `JevDecisionRecord` gain `irreversible`; `JevDecisionClient` gains the
  provided method `choose_gated` and `JevBrowser` the provided method
  `refuse_cookie_banner`; `JevEngineConfig` gains `with_irreversible_gate`,
  `with_irreversible_authorized` and `with_cookie_banner_refusal(bool)`, and
  banner refusal is on unless that is given `false`.
- The `roder` binary names its TLS crypto backend at start. Both rustls
  backends are compiled in, so a TLS websocket (the Codex provider's, or a
  `wss` `JEV_CDP_URL`) panicked.

## 0.2.0 (2026-09-26)

### Breaking Changes

#### Release the Responses loop and Codex patch parity improvements as Roder 0.2, including dependent crates built against the new shared API. Isolate config-dependent tests from process environment and saved authentication. Update shell-include coverage to the current Plan process policy.

Breaking change: apply_patch accepts only the canonical patch argument and Codex patch syntax. Crate consumers must rebuild against the new shared API versions.

## 0.1.25 (2026-09-26)

### Features

#### Select Codex as a complete agent backend for Roder

Add an extension service for complete agent backends and a Codex app-server implementation. Roder app-server maps its thread, turn, streaming event, and approval APIs to Codex, so existing Roder clients and the TUI can use Codex as the agent runtime.

Refresh GPT-6 and Claude Opus 5.5/Sonnet 5 catalog entries and map Codex token usage into Roder's turn counters.

### Fixes

#### Per-turn OpenAI service tier (Fast mode), and GPT-6 Sol and Luna

A caller can now choose the OpenAI service tier for a turn.
`StartTurnRequest::service_tier_override` (for example `"priority"` for Fast
mode) is carried to every inference round of the turn as
`RuntimeHints::service_tier`. The OpenAI Responses provider sends it as the
top-level `service_tier` request field only on the OpenAI profile; OpenRouter,
xAI, and Fireworks never receive it. `None` keeps the provider default.

The tier OpenAI reports it actually served (`response.service_tier`) is recorded
on `TokenUsage::service_tier`, so a biller can tell a request that ran fast from
one that was downgraded to `"default"` under load. Both new fields are optional
and default to absent when older payloads are deserialized.

`StartTurnRequest` gains a public field, so code that builds it with a struct
literal must add `service_tier_override: None`.

The OpenAI/Codex catalog adds `gpt-6-sol` (efforts `low` through `max`, like
`gpt-6-astra`) and `gpt-6-luna` (efforts `low` through `max`, like
`gpt-5.6-luna`), so per-turn reasoning validation accepts them.

#### Persist browser pairing across Roder restarts

Pairing the browser extension used to last exactly as long as one Roder process:
`/remote` minted a fresh random token on every start and listened on an
OS-assigned port, so the endpoint and token the extension had stored were both
dead after a restart and the user had to walk the `/pair` flow again.

The token and the bound loopback port are now stored in
`<config-dir>/remote-pairing.json` (owner-only, never logged) and reused, and a
Roder that finds that file brings the listener back up on the same endpoint at
startup. Pair once and later runs reconnect with no user action. `/remote
regenerate` — new alias `/remote unpair` — rotates the token and revokes every
paired browser; a remembered port that is already taken falls back to an
ephemeral port, which is then remembered in turn.

Also fixes a stack overflow that aborted the TUI on its first turn. `main` used
a bare `#[tokio::main]`, so the agent-loop future ran on a worker thread with
tokio's 2 MiB default stack — the Windows main, the roadmap TUI and the
app-server already spawn themselves on 32 MiB for exactly this reason. All the
Roder runtimes now set that stack size for their worker threads too.

## 0.1.24 (2026-09-12)

### Fixes

#### Add Gemini 3.7 Flash and Grok 4.6 to provider model catalogs

Expose Gemini 3.7 Flash and Grok 4.6 through native, Cursor, xAI, SuperGrok,
and OpenRouter integrations with provider-specific context windows and
reasoning controls. Retire Grok 4.5 and Grok Build from active catalogs.

#### Ship local hooks, new frontier models, and wait_agent mailbox wakeup

The `roder` CLI now includes Codex-compatible local project hooks (session-scoped
`SessionStart`, deny/chaining fixes, tighter diagnostics), Gemini 3.7/3.8 Flash,
Grok 4.6, GPT-6 Astra, and Claude Fable 5.1, plus a `wait_agent` fix so mailbox
activity queued before the waiter starts is observed.

## 0.1.23 (2026-08-06)

### Fixes

#### Fix Shift+Enter newline in the composer

Make Shift+Enter insert a newline instead of submitting. Inside tmux, enable
CSI-u extended keys (respawning the pane once when needed) so the terminal can
distinguish Shift+Enter from Enter. Also accept Ctrl+J and Alt+Enter as newline
fallbacks when the terminal cannot report modifiers.

## 0.1.22 (2026-08-06)

### Fixes

#### Fix DeepSeek thinking mode reasoning in Ctrl+P and tool rollouts

DeepSeek models advertise real thinking efforts again, stream
`reasoning_content`, send the DeepSeek `thinking` toggle, and pass CoT back on
tool-call turns.

## 0.1.21 (2026-08-06)

### Fixes

#### Expand Codex-style `user://` tool paths to `$HOME`

File lookup tools resolve skill-style `user://...` paths against the home
directory and `workspace://...` against the workspace root, so agents can open
canonical skill paths instead of treating the scheme as a literal relative path.

## 0.1.20 (2026-08-05)

### Fixes

#### Add Ultra mode as a first-class multi-agent mode for any model

Make Codex Ultra's proactive multi-agent policy a concrete Roder mode
(`/ultra`, `thread/set_ultra_mode`, `settings/get.ultraMode`,
`ultra/modeChanged`), available for every model — not only Sol/Terra Ultra
reasoning effort. Sol/Terra Ultra effort still maps to max wire effort and
enables proactive multi-agent without requiring the mode flag.

Also: `task` / `agent_swarm` children inherit the parent thread's live
provider+model (so SuperGrok stays on grok-4.5), and lane `max_concurrent`
can be raised per request for large fanouts instead of hard-failing at the
old scout cap of 4.

## 0.1.19 (2026-08-04)

### Fixes

#### Recover from Grok prompt-length overflows and advertise xhigh

Detect xAI/Grok `maximum prompt length` (and related context-overflow) errors as
context-limit failures, then force-compact and retry the live turn in place
(with a second attempt that strips the last bulky item). Compaction summary
inference shrinks its head and falls back to deterministic summaries when the
summary request itself overflows. Grok reasoning catalogs now include `xhigh`.

## 0.1.18 (2026-08-03)

### Features

#### Add `/review`: a read-only review sub-turn with structured findings and pluggable review publishers

`/review` runs a detached, read-only reviewer over the working diff, a base
branch, a commit, or a free-form scope, and returns prioritized findings with
file/line locations. Findings render in a new TUI panel where they can be kept
or dropped, and are exposed over the app-server as `review/start`,
`review/publish`, and `review/publishers/list` plus `review/started`,
`review/completed`, `review/failed`, and `review/published` notifications.

Publishing goes through a new `ReviewPublisher` extension service. The
first-party `roder-ext-github-review` publisher submits findings as GitHub pull
request review comments over the `gh` CLI or the REST API, with diff-hunk
prefiltering and a dry-run mode. Configure it under `[review]` and
`[review.publishers.github]`. Each `[review.publishers.<id>]` block is stored
opaquely and parsed by the publisher's own crate, so adding a platform does not
change the core config types.

Also fixes `roder app-server`, which built its Tokio runtime in current-thread
mode. Providers that bridge a synchronous callback back into async work call
`tokio::task::block_in_place`, which panics outright on a current-thread
runtime, so the `claude-code` provider aborted the server on its first
Roder-executed tool call. The app-server now uses a multi-threaded runtime like
the TUI entry point.

## 0.1.17 (2026-07-23)

### Features

#### Parallel search + extract web tools

Fix Parallel.ai Search against the current V1 API (`advanced_settings` for
max_results/domain filters), add `parallel_extract` for URL markdown extraction,
auto-install Parallel tools when it is the selected web_search provider, and
inject short Parallel web-access instructions into the developer prompt when
those tools are available.

## 0.1.16 (2026-07-23)

### Features

#### Add DeepSeek Platform inference provider

Adds first-class `deepseek` provider support labeled "DeepSeek Platform", using
DeepSeek's OpenAI-compatible Chat Completions API at `https://api.deepseek.com/v1`
with `DEEPSEEK_API_KEY` auth and built-in models `deepseek-chat`,
`deepseek-reasoner`, `deepseek-v4-flash`, and `deepseek-v4-pro`.

## 0.1.15 (2026-07-21)

### Fixes

#### Fix OpenCode DeepSeek multi-step tool rollouts

Refresh the OpenCode Zen model catalog (drop disabled free DeepSeek IDs, add
current free models and paid `deepseek-v4-flash` / `deepseek-v4-pro`), coalesce
parallel tool calls into valid chat-completions histories for longer DeepSeek
rollouts, and surface clearer OpenCode ModelError/CreditsError messages.

## 0.1.14 (2026-07-21)

### Fixes

#### Hosted browser authentication and request policy seams

Allow hosted deployments to resolve external bearer credentials into dynamic
tenant contexts, authenticate browser WebSockets through the
`roder.remote.v1` subprotocol, and apply a deployment request policy that can
rewrite or deny JSON-RPC calls before dispatch. Hosted health probes remain
unauthenticated for deployment schedulers.

Open hosted sockets now revalidate their bearer before every request and on a
bounded timer while idle, so external credential expiry and service-account
revocation stop request dispatch and notification delivery without waiting for
the client to reconnect or send another message. The gateway periodically
evicts idle tenant runtimes and stops that lifecycle loop during shutdown.

Externally resolved tenant ids now map to collision-resistant data directories;
existing lowercase slug tenant directories retain their original paths.

`turn/start` can now refresh a thread's volatile MCP bearer token without
persisting the credential in thread metadata.

## 0.1.13 (2026-07-21)

### Features

#### Eval loop persistence: continue past tool-failure limit and nudge on empty finalization

Adds two `[reliability]` knobs so eval-style runs keep working instead of
finalizing early:

- `continue_on_failure_limit` (default `false`): when a turn hits
  `max_consecutive_tool_failures`, reset the consecutive-failure counter, nudge
  the model to keep going, and continue the round loop instead of stopping.
  Bounded by `max_tool_failures_per_turn`, `max_model_calls_per_turn`, and the
  per-turn tool-round cap.
- `empty_tool_call_nudges` (default `0`): number of times a non-interactive/eval
  turn is nudged to verify completeness when the model returns a final message
  with no tool calls, before genuinely ending the turn.

Both default to the safe (off) behavior for interactive and plain
non-interactive runs; the `eval` runtime profile enables them by default
(`continue_on_failure_limit = true`, `empty_tool_call_nudges = 1`), and explicit
`[reliability]` config keys still override the profile defaults. Also strengthens
the eval-profile persistence instructions to keep working until the task is fully
solved and verified.

#### Add bounded lifecycle recovery, cleanup proof, and shutdown diagnostics

Roder now persists redacted per-turn lifecycle records, reconciles interrupted
turns after restart, and reports bounded cleanup ownership rather than treating
an aborted runtime task as proof that provider work was reaped. Local process
tasks drain through graceful signal, forced kill, and reap; remote tasks use the
remote runner cancellation API; and the Claude Code provider uses a vendored SDK
cleanup path with offline real-child regression coverage.

The app-server adds lifecycle notifications, `runtime/drain`, and
`lifecycle/metrics`; the CLI and TUI expose durable recovery state. A shared
`[lifecycle]` configuration controls shutdown budgets, task policy, bounded
process diagnostics, and compatible legacy shutdown fallbacks.

## 0.1.12 (2026-07-10)

### Fixes

#### Match Codex V2 Ultra agent lifecycle semantics

#### Added

- Added Codex V2-style canonical agent trees, full/empty/last-N context forks,
  nested agents, reusable follow-up turns, mailbox-aware waiting, and
  non-destructive interruption.
- Added exact parent model, provider, Ultra reasoning, workspace, policy, tool,
  runner, and live developer-context inheritance for spawned agents.
- Added full `team/started`, `team/member/started`, and terminal result details
  to the app-server protocol.

#### Changed

- `send_message` now queues coordination without starting an idle agent, while
  `followup_task` starts or steers the existing canonical agent thread.
- Child final results and terminal errors are delivered automatically to their
  direct parent, and completed identities remain available for later work.
- Inter-agent delivery now uses typed `MESSAGE`, `NEW_TASK`, and `FINAL_ANSWER`
  envelopes with canonical sender and recipient paths.

#### Fixed

- Fixed spawn-capacity, completion/follow-up, interruption, mailbox batching,
  acknowledgement, restart, and wait races found by comparison with Codex V2
  and Claude Code agent workflows.
- Prevented full-history children from replaying parent orchestration by making
  the newest `NEW_TASK` payload the authoritative child assignment.
- Preserved spawn-time live instructions, developer context, and model
  selection across reusable follow-up turns.
- Prevented interrupted-turn mailbox reservations from stranding queued
  messages or accepting stale delivery acknowledgements.
- Bounded recursive agent paths to five levels below `/root`, rejecting deeper
  spawns before creating team or thread state.

## 0.1.11 (2026-07-09)

### Fixes

#### Add GPT-5.6 Codex models and Ultra mode

Expose GPT-5.6 Sol, Terra, and Luna plus GPT-5.4 in the OpenAI and Codex
catalogs, with the current context windows, defaults, and reasoning-effort
menus. Make Sol the default Codex model.

Keep Ultra as a first-class Roder effort for Sol and Terra while mapping it to
the provider's `max` wire effort. Ultra enables proactive, bounded multi-agent
delegation; lower Sol and Terra efforts remain explicit-request-only.

## 0.1.10 (2026-07-09)

### Fixes

#### Add Grok 4.5 to xAI and SuperGrok providers

Expose `grok-4.5` (500k context, default high reasoning, low/medium/high) as the
default model for both the `xai` API-key provider and SuperGrok OAuth. Keep
legacy Grok 4.3 / 4.20 and SuperGrok Build/Composer entries selectable.

## 0.1.9 (2026-07-07)

### Fixes

#### Make provider browser auth robust on WSL and add Kimi Code API key login

Print auth URLs before opening browsers, fall back to WSL-friendly browser commands, and allow `roder auth login kimi-code --api-key [KEY]`.

## 0.1.8 (2026-06-30)

### Fixes

#### Dependency refresh and runner lifecycle method manifest

Register the `runners/pause`, `runners/resume`, `runners/detach`, and
`runners/rejoin` methods in the app-server method manifest and regenerate the
checked-in JSON schema and the TypeScript/Python generated client types so they
expose the runner lifecycle surface.

Refresh dependencies across the workspace and SDKs after validating each change:

- Rust: semver-compatible lockfile updates plus major bumps of `which`
  (6 -> 8), `tokio-tungstenite` (0.28 -> 0.29), `rcgen` (0.13 -> 0.14),
  `rusqlite` (0.38 -> 0.40), and `sqlx` (0.8 -> 0.9). Fixed a `time` 0.3.52
  deprecation (`format_description::parse` -> `parse_borrowed`). The
  `agent-client-protocol-schema` 1.x major is deferred because it renames the
  ACP type surface and needs a dedicated ACP-compliance migration.
- TypeScript/edit-tools: bump `@types/node` to v26.
- Python SDK: refresh the uv lock (anyio, pytest, pyright, idna).

## 0.1.7 (2026-06-30)

### Features

#### Blaxel sandbox runner with pause, resume, detach, and rejoin

Replace the placeholder Blaxel runner passthrough with a first-party Blaxel
Sandboxes provider that drives the real control-plane (`/sandboxes`) and
per-sandbox (process/filesystem/preview) REST APIs.

The remote-runner contract gains optional, defaulted lifecycle support so a
runner-bound thread can pause its sandbox toward standby, resume it, fully
detach (releasing the local session while keeping the sandbox alive), and
rejoin the same sandbox from persisted thread state — including across a
process restart, with no orphan sandbox creation. New `RunnerCapabilities`
flags (`pausable`, `detachable`) and `RemoteRunnerSession`/`RemoteRunnerProvider`
methods (`pause`, `resume`, `detach`, `rejoin_session`) default to no-op/false so
existing providers are unchanged.

Exposed through new app-server JSON-RPC methods (`runners/pause`,
`runners/resume`, `runners/detach`, `runners/rejoin`) and a `roder runners` CLI.
The Blaxel credential is sourced from the environment (`BLAXEL_API_KEY` /
`BL_API_KEY`, with `BL_WORKSPACE`) and never written to session state.

A selected runner now actually routes coding tools into the sandbox: a
runtime-level destination (TUI runner picker or config `default_destination`)
auto-binds new threads when the provider advertises a default workspace via the
new `RemoteRunnerProvider::default_workspace` (Blaxel opts in; other providers
are unchanged). Verified live end to end against a real Blaxel account: TUI
shell/file tools execute inside an Alpine sandbox, and pause/resume/detach/rejoin
work through the CLI.

## 0.1.6 (2026-06-26)

### Features

#### Agent-swarm mode

Add a Roder-native `agent_swarm` fanout tool and `/agent-swarm` (alias `/swarm`)
commands (roadmap phase 104). A lead model can launch many homogeneous
subagent tasks from one `prompt_template` (with the `{{item}}` placeholder) over
an `items` array, optionally resuming existing agents via `resume_agent_ids`,
and receives an ordered `<agent_swarm_result>` summary with completed/failed/
aborted counts and resumable agent ids. A bounded scheduler paces launches
(initial burst then one per interval), honors an optional concurrency cap,
preserves input order, and supports cooperative cancellation. Configure via
`[agent_swarm]` or `RODER_AGENT_SWARM_*` env. The `/agent-swarm on|off|status`
command toggles a persistent swarm reminder; `/agent-swarm <prompt>` runs one
swarm task.

### Fixes

#### Server-side agent-swarm mode

Move agent-swarm mode from TUI-only client state to runtime/app-server state so
every client benefits (roadmap 104). Adds the `thread/set_agent_swarm_mode`
app-server method, an `agentSwarmMode` field on `settings/get`, and an
`AgentSwarmModeChanged` event. When swarm mode is active the runtime injects the
canonical swarm reminder into each turn's developer instructions
(`Runtime::set_agent_swarm_mode` + `apply_agent_swarm_mode`), so the model is
nudged toward the `agent_swarm` fanout tool regardless of which client drove the
turn. The TUI now toggles swarm mode through the method and no longer prepends
the reminder client-side. Also fixes two pre-existing method-manifest ordering
issues (`auth/kimi-code/*`, `thread/compact`).

## 0.1.5 (2026-06-26)

### Fixes

#### Fix needing a second Ctrl+C to exit a live Claude Code session

Interrupt any in-flight turn during TUI teardown and exit the process cleanly
once the terminal is restored, so a single Ctrl+C fully exits even when an
in-process provider (e.g. Claude Code) has spawned a CLI subprocess whose
runtime tasks would otherwise block shutdown.

## 0.1.4 (2026-06-24)

### Features

#### Manage external web-search providers from the TUI

Extend the "Web search provider" settings submenu to list the external provider
router options (firecrawl, tavily, perplexity, parallel, synthetic) alongside
the hosted modes, showing each provider's enabled and API-key-configured status
and the active selection. Selecting an external provider persists
`[web_search] mode = "external"`, the chosen `provider`, and enables that
provider's sub-section in user config (applies on restart).

The same hosted modes and external providers are also selectable from the
`Ctrl+P` command palette, and both the menu and palette fall back to reading
providers directly from user config when app-server settings are unavailable.

`settings/get` and `settings/set_web_search` now report the external-router
snapshot via `WebSearchSettings { external_enabled, external_provider, providers }`
and accept an optional `external_provider` selection. New `roder-config`
helpers (`save_web_search_external_provider`, `WebSearchConfig::provider_configured`,
`WebSearchConfig::router_snapshot`, `web_search_router_snapshot`) back the
persistence, status checks, and config-only fallback.

Synthetic web search now auto-configures from the synthetic inference provider:
because both share `SYNTHETIC_API_KEY`, pasting the synthetic provider key
(`providers/configure`) makes the synthetic search provider report as
`key configured`, enables its `[web_search.synthetic]` sub-section, and lets it
resolve the borrowed key at runtime — no separate web-search key entry needed.

## 0.1.3 (2026-06-22)

### Features

#### Add first-party Synthetic inference provider

Adds the `synthetic` provider using Synthetic's OpenAI-compatible Chat
Completions API. The provider ships built-in `syn:` model aliases
(`syn:large:text` default, plus `syn:small:text`, `syn:large:vision`,
`syn:small:vision`), preserves concrete `hf:{owner}/{model}` ids across config,
discovery, and selection, and resolves credentials only from
`SYNTHETIC_API_KEY`/`RODER_SYNTHETIC_API_KEY` or `[providers.synthetic]`. The
provider is visible without credentials so app-server and TUI can show setup
state, and turn-time inference fails locally with setup guidance when the key
is missing. The TUI provider menu points to the Synthetic dashboard for API-key
setup instead of the generic fallback URL.

### Fixes

- Stabilize Roder startup, streaming responses, and provider behavior

## 0.1.2 (2026-06-16)

### Features

#### Fireworks AI inference provider

Add the first-party `fireworks` inference provider with account-scoped model ids, Fireworks-specific API-key configuration, OpenAI-compatible Responses transport, offline model metadata, model discovery, and app-server provider-list coverage.

### Fixes

#### Added first-class `kimi-code` (aliases: `kimi`, `moonshot`) inference provider and `roder-ext-kimi-code` crate.

- Kimi Code subscription OAuth uses the managed API (`api.kimi.com/coding/v1`) with Kimi device headers and `kimi-code-cli` User-Agent; API keys still use Moonshot Open Platform (`api.moonshot.ai/v1`).
- Catalog entry + `kimi-for-coding` model (K2.7 Code).
- Device OAuth against `auth.kimi.com` with `roder auth login kimi-code`, TUI/app-server `auth/kimi-code/*`, and token storage under `~/.roder/auth/kimi-code.json`.
- API key fallback via env/config (`KIMI_CODE_API_KEY`, `RODER_KIMI_CODE_API_KEY`).
- Registered via extension host (always available, like SuperGrok).
- Docs: `docs/roder-kimi-code-provider.md`.
- Live smoke test added (opt-in via `RODER_KIMI_CODE_LIVE=1`).

## 0.1.1 (2026-06-15)

### Features

#### First-party image generation providers (OpenAI GPT Image and Google Gemini Nano Banana)

Provider-neutral image generation through the core media API: an image-capable
`MediaGenerationRequest`/multi-output `MediaGenerationResponse` contract, a new
`ProvidedService::MediaGenerator` extension service, a runtime media generation
service backing the canonical `media_generate_image` tool with a deterministic
offline fallback, new `roder-ext-openai-images` (`gpt-image-2` plus legacy ids)
and `roder-ext-google-images` (Nano Banana 2/Pro/base) provider crates,
`[media.image_generation]` config, `media/image/providers/list` and
`media/image/generate` app-server methods, `roder media` CLI commands, palette
entries, and regenerated schemas/SDK stubs. Live provider smokes stay opt-in
behind `RODER_OPENAI_IMAGE_LIVE` / `RODER_GEMINI_IMAGE_LIVE`.

#### One-command Roder package install (`roder install npm:/git:/path`)

Roder packages bundle process extensions, skills, slash commands, and themes
behind a root `roder.toml` manifest. Install from npm, git (shorthand, SSH,
raw URLs, pinned refs), or local paths; manage with `roder packages
list|resources|enable|disable|approve|filter|sync|init`, `roder remove`,
`roder update`, and ephemeral `-e` loading. Resources surface through the
existing skills/commands/theme registries; the process-extension protocol
gains manifest-declared tool providers served over `tools/call`. New
app-server `packages/*` methods, a `/packages` builtin, and a Packages
palette section round out the surfaces. npm lifecycle scripts stay disabled
unless `--allow-scripts` is passed, and package process extensions never
launch before explicit approval.

### Fixes

- Add a stdio Agent Client Protocol v1 adapter backed by the Roder app-server runtime.

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.
