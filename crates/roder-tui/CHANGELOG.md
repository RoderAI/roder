## 0.5.55 (2027-01-02)

### Fixes

#### Show SuperGrok as Grok Build and make its sign-in more reliable

- The SuperGrok provider is now shown as Grok Build. Its id is still `supergrok`, so saved settings and threads keep working, and `grok-build` is accepted too.
- If you have not signed in to it in Roder, Roder uses the Grok Build CLI's sign-in when that is an xAI account. It only reads that sign-in. Grok Build sign-ins through Cursor still need `roder auth login supergrok`.
- The saved sign-in is now readable only by you.
- Several Roder processes no longer refresh the sign-in at the same time, which could sign you out.
- When xAI rejects a token early, Roder refreshes it and retries instead of failing the turn.
- Sign-in and refresh requests now time out instead of hanging.

## 0.5.54 (2026-12-28)

### Features

#### Sign in to Roder Cloud from the browser

`roder auth login roder-cloud`, `/auth roder-cloud` and Accounts in Flash now sign in through your browser and load the models on sale. App-server clients can call `auth/roder-cloud/login`, `status` and `logout`.

Roder Cloud turns now stream and can call tools, use images, reason and run at the `fast` and `ultrafast` service tiers. The built-in `roder.cloud/*` model names are gone, because the list comes from the service, and no base URL needs to be set.

## 0.5.53 (2026-12-28)

### Fixes

#### Move queued prompts with arrow buttons

Each queued prompt in the terminal now has up and down buttons beside edit, steer and del. Click one to move that prompt a place earlier or later.

## 0.5.52 (2026-12-28)

### Fixes

#### Reorder queued prompts

You can now move any queued prompt to any place in the terminal. Drag its row, or press Alt+Up or Alt+Down to pick one, Up and Down to choose another, and Alt+Up and Alt+Down to move it. Enter finishes. Before, Alt+Up and Alt+Down only sent the first prompt to the back or the last to the front. With more than three queued prompts, the list scrolls to the one you picked.

## 0.5.51 (2026-12-28)

### Fixes

#### Choose the image model from the menu, and update Gemini

Ctrl+P has a new "Image model" screen with every OpenAI and Google image model. Your choice is saved and applies to running threads, and Roder uses it unless you ask for another model. If the provider has no API key yet, you can paste one there.

- Google images now default to Nano Banana 3, with sizes up to 8K and transparent backgrounds. Nano Banana 2.1 and Nano Banana 2 Lite are new too.
- Gemini and Vertex AI add Gemini Helium (the new default), Neon, Carbon, Hydrogen, 3.6 Flash and 3.5 Flash-Lite. Gemini 3.5 Flash, 3.7 Flash, 3 Flash Preview and 3.1 Flash-Lite Preview are no longer listed.
- Each Gemini model offers only the thinking levels Google accepts, including `xhigh` where supported.
- Gemini's thinking is shown as it works, and thinking tokens count as output in usage.
- A blocked prompt or an error in the middle of a Gemini reply is reported instead of ending the turn silently.
- The Gemini API key is no longer part of the request URL.

## 0.5.50 (2026-12-28)

### Fixes

#### Set up MCP servers from inside Roder

Ask Roder to add an MCP server and it can now do it by itself, without a restart. `/mcp`, or Ctrl+P and "MCP servers", shows every server with its state and tools, and lets you turn it on or off, sign in or out, reconnect or remove it. `roder mcp` does the same from a shell.

- Local servers (a `command`) now work with every model, not only Claude.
- `~/.roder/mcp.json` is read without setting `RODER_CONFIG_DIR`, and changes to it or to a project's `.mcp.json` apply right away.
- Servers that need a sign-in open the browser. Logins are stored privately and renewed automatically.
- A project server that runs a program or reads your environment stays off until you allow it.
- `${NAME}` in a server entry reads an environment variable.
- The terminal opens without waiting for MCP servers to answer.

## 0.5.49 (2026-12-28)

### Fixes

#### Generate images with GPT Image 2.6

OpenAI image generation now defaults to `gpt-image-2.6-flare`, and `gpt-image-2.6-sunburst` is available for detailed work and editing. The GPT Image 2.5 models stay selectable. The image tool no longer suggests the older `gpt-image-2` to agents.

## 0.5.48 (2026-12-28)

### Fixes

#### Scroll smoothly in the terminal

The mouse wheel and trackpad now glide through the transcript, side chat, agent view and tool details instead of jumping about ten rows at a time. A burst of trackpad events redraws at most 60 times a second, and frames no longer tear in terminals that support synchronized updates. Clicking or pressing a key stops the glide. Set `smooth_scroll = false` under `[tui]` to jump as before; `scroll_speed` still sets the distance.

## 0.5.47 (2026-12-28)

### Fixes

#### Inspect MCP calls in the terminal

Click an MCP call, or select it and press Enter, to see its arguments and result. Calls that Claude Code runs itself, such as Claude in Chrome, now report their real output and errors. They stay marked as running until the result arrives, and calls without arguments no longer look stuck.

## 0.5.46 (2026-12-28)

### Fixes

#### Show links inside bold text as links

Markdown links inside bold or italic text now show as a clickable label instead of raw `[label](url)` text. Bare `http://` and `https://` addresses are clickable too, and underscores in addresses and names like `foo_bar_baz` are no longer dropped.

## 0.5.45 (2026-12-28)

### Fixes

#### Open the model menu instantly

Ctrl+P opens at once instead of waiting for every provider. Model lists come from `models-cache.json` and refresh in the background when they are stale, including Roder Cloud and custom providers, which used to fetch on every open. Listing models no longer tries to renew an expired SuperGrok sign-in. A failed refresh waits a minute before trying again, and providers no longer overwrite each other's cached lists.

## 0.5.44 (2026-12-27)

### Features

#### Show the command in Run rows

**Run** rows in the timeline now show the command that ran, cut to the width of the terminal. They used
to show a short name such as `gh pr view`, or just `shell command` for scripts Roder could not name.
Expand a row to see the whole script. Rows that only read, search, write or edit files keep their short
names.

## 0.5.43 (2026-12-27)

### Fixes

#### Plan workflows with /workflow

Typing the word "workflow" in a prompt no longer opens the workflow planner or takes over Enter and Esc. Use `/workflow <task>` to draft a workflow. The `trigger_word_enabled` setting and `RODER_DYNAMIC_WORKFLOWS_TRIGGER_WORD` variable are gone.

## 0.5.42 (2026-12-24)

### Fixes

- `--model` no longer changes your default model. `roder exec` never writes your config, and stops with an error when the `--model` provider is unknown or has no credentials instead of running another model. In a TUI started with `--model`, changing the model or effort applies to that session only.

## 0.5.41 (2026-12-24)

### Features

#### Name long commands, and other display fixes

- Rows for long shell commands no longer show just **Run**. Commands over 500 characters lost their text
  before they reached the screen.
- Thinking blocks no longer end with extra blank lines.
- The rows in the context popup now add up to the total. Input read from cache is listed separately,
  since it is part of the other rows.
- If the chosen web search provider has no API key, Roder says at startup and in the menu that search
  is off.

## 0.5.40 (2026-12-24)

### Fixes

#### Bring back queued prompts reliably

If another Roder still had a thread open for a moment, or a program was starting at the wrong time, a
restarted Roder could hide that thread's queued prompts and unfinished draft, and stop saving new ones
for the whole session. It now keeps trying, and brings them back once the thread is free.

If a thread stays open in another Roder, or its saved drafts can't be read, the conversation says so.
Recovered prompts still wait for you to press Enter.

## 0.5.39 (2026-12-23)

### Features

#### Click the model or reasoning effort to change it

In the top row and under the prompt, clicking the model opens the models menu, and clicking the
reasoning effort opens the effort menu for the current model.

Opening the menu in a resumed thread no longer makes Roder show your default model instead of the
thread's.

## 0.5.38 (2026-12-23)

### Features

#### Show the current folder in the top row

The top row now shows the folder you are working in, such as `~/w/roder`, instead of the thread ID.
On narrow terminals it is shortened to its last parts. The thread ID is still printed in the resume
command when you exit.

## 0.5.37 (2026-12-23)

### Features

#### Open images and links on your own computer in Rex

In a Rex terminal, **Open** under an image or video, links in replies and API key pages now go through
`rex open`. They open on the computer you are using, not the machine Roder runs on.

If something can't be opened, Roder now says why in the conversation.

Rex only allows this when **Remote Control** is on in that computer's Rex.app, under Settings > General.

## 0.5.36 (2026-12-23)

### Features

#### Show what shell commands do

Shell rows now name the files a command reads and the patterns it searches for, even when it starts with
`cd`, prints headings or loops over files. For example, `cd app && cat a.rs; sed -n 1,40p b.rs` shows as
`Read a.rs, b.rs:1–40` instead of `Run commands cd, cat +1 more`.

Commands that change something lead with that: `Run cargo test`, `Edit a.rs`, `Write notes.md`.

## 0.5.35 (2026-12-23)

### Features

#### Use a 500K context window for Claude models

Claude models on Anthropic and Claude Code now work to a 500,000-token context window, the same as
GPT and Codex models. Before, Roder showed 1M, while Claude Code compacted at its own limit.

The setting in Settings > Context window now covers Claude too. Set it to 1000000 to use the full
window.

## 0.5.34 (2026-12-23)

### Features

#### Ask a side question while Roder works

`/side` opens a side chat about the current conversation, even while a turn is running. `/btw` does
the same. The side chat can read and search files but not change them. The main thread never sees
it, and Esc closes and deletes it.

## 0.5.33 (2026-12-23)

### Fixes

#### Run Flash Project work autonomously

Inherit Flash's bypass policy for coordinator messages, worker assignments and automatic reviews. Avoid routine confirmation requests and leave outstanding prompts untouched.

## 0.5.32 (2026-12-23)

### Fixes

#### Keep separate assistant messages apart while streaming

Two assistant messages in a row no longer run together as one sentence in the live transcript. This
mostly showed up with Claude Code, when it looked up tools between the two messages.

## 0.5.31 (2026-12-23)

### Features

#### Switch web search providers without a restart

Choosing Firecrawl, Tavily, Perplexity or Parallel in Settings > Web search provider now applies
right away, in open threads too. So does going back to hosted search or turning it off.

The menu also shows where each API key comes from: a saved key, or an environment variable such as
`FIRECRAWL_API_KEY`. You can switch from a saved key to the variable there.

## 0.5.30 (2026-12-22)

### Features

#### Choose how streamed text appears

New text in the terminal UI now lands white-hot and cools like an ember. Silk, Decrypt, Stardust and
Off are the other choices, under Settings > Text animation, with a live preview.

Long replies no longer scroll their last lines out of view when many paragraphs wrap.

## 0.5.29 (2026-12-22)

### Features

#### Set web search API keys from the menu

Choose Firecrawl, Tavily, Perplexity or Parallel under Web search provider to paste its API key.
Ctrl+O opens the page where that provider creates keys. All four are now in the standard build, so a
saved key works after a restart. The menu lists only the providers that your build includes.

Ctrl+O on a model provider's key screen now opens that provider's own page. Most providers opened
OpenCode's site before.

## 0.5.28 (2026-12-22)

### Features

#### Ask a thread to do something on a schedule

Say "do this every 2 hours" or "check CI every weekday at 9" in a Roder Flash thread. Roder saves the schedule with the thread, runs it in the same conversation even with the window closed, and moves the thread to an **Automations** section in the sidebar. Pause or remove it from the thread's menu. The automations API also now opens its default store instead of failing on an unexpanded `~`.

## 0.5.27 (2026-12-22)

### Features

#### Play videos in the terminal

Ask Roder to show you a video and it plays in the transcript, with Play, Pause and Open buttons.
Playback is silent, needs ffmpeg, and works in Rex, Ghostty and Kitty. `view_image` now accepts
MP4, MOV, WebM, MKV and AVI files and gives the agent a contact sheet of frames.

Choosing a web search provider that is not available no longer stops Roder from starting. Web
search is turned off with a warning instead. Resumed threads no longer show raw image data in tool
rows.

## 0.5.26 (2026-12-22)

### Features

#### Use the terminal UI with the mouse

Menus, dialogs, pickers and completion lists in the terminal UI now respond to the mouse. Click a
row to choose it, scroll with the wheel, click a key hint such as `Esc close`, or click outside a
menu to close it. A new Menu button at the bottom right opens the main menu. Tool approvals only
respond to their own buttons.

Clicking anywhere on an inline image opens it. Buttons are filled and light up under the mouse.

## 0.5.25 (2026-12-22)

### Features

#### Show images inline in Rex and give them Open and Copy buttons

The terminal UI now recognises Rex and draws attached, viewed and generated images in the
transcript. Images are centered and larger, with `[Open]` and `[Copy]` beneath them. Generated
images stay visible after a finished turn folds its tools, and images return after a resize.

## 0.5.24 (2026-12-22)

### Features

- Ctrl shortcuts such as Ctrl+C and Ctrl+D work with Russian, Ukrainian, Greek, Hebrew, Arabic, Korean and Thai keyboard layouts active.

## 0.5.23 (2026-12-20)

### Features

- Show pull requests, generated images and file changes from the current thread in Roder Flash's Details menu.

## 0.5.22 (2026-12-19)

### Fixes

- Choose GPT-6.3 Astra Persistent directly from the model picker on OpenAI and Codex connections that advertise persistent reasoning.
- Keep Flash follow-ups and attachments until their turns finish successfully. Pause for review after failures, group repeated errors, and show stepped questions with custom answers above the composer. Support Boat terminals and simplify image and change previews.
- Open Roder settings directly from a Flash chat with Cmd+, on macOS or Ctrl+, on Windows and Linux.
- Show consecutive image views side by side under one counted heading in Flash, with individual previews and tool details.
- Simplify native model picker filtering without changing its behavior.

## 0.5.21 (2026-12-15)

### Features

- Keep terminal turns running with `roder --persistent`. Switch threads, recover drafts and queued inputs, inspect edits and project workers, and edit goals without replacing the current prompt. Search models by provider and effort, recover expired sign-ins, and navigate folded work in long transcripts.

## 0.5.20 (2026-12-15)

### Fixes

#### Keep the Flash scrollbar sized for the whole thread after restart

Flash remembers transcript height at the current pane width and uses stored
message counts to estimate unloaded history. Scrollbar jumps can reach earlier
pages without moving the viewport to each intermediate page.

## 0.5.19 (2026-12-15)

### Features

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

## 0.5.18 (2026-12-15)

### Fixes

#### Dictate into Flash with your ChatGPT sign-in

Use a configured speech provider independently of the chat model. Flash now records directly on macOS, shows microphone levels, and lets you confirm or cancel before transcribing into the draft.

## 0.5.17 (2026-12-15)

### Fixes

- Offer Persistent reasoning for GPT-6.3 Astra in Roder and Flash, preserving server timing across tool calls.

## 0.5.16 (2026-12-15)

### Fixes

- Edit, pause, resume or clear a goal directly from the Flash composer without disturbing a message draft.

## 0.5.15 (2026-12-15)

### Fixes

- Inspect an indented Chrome page outline, target controls by role and accessible name, reload a tab, and wait for visible or hidden elements in Flash.

## 0.5.14 (2026-12-14)

### Fixes

- Use Chrome captions, staged uploads, site downloads, and optional history and bookmark access from Flash.
- Show Chrome actions and the latest visible tab preview in Flash. Start Chrome in Control mode and respect the extension's site permissions.

## 0.5.13 (2026-12-14)

### Fixes

- Show context compaction as a single updating divider in Flash, with before and after token counts and elapsed time instead of repeated System messages.

## 0.5.12 (2026-12-14)

### Fixes

- Name new Flash conversations with concise task titles instead of clipped opening prompts. Update the sidebar and bookmarks in the background while preserving manual names.

## 0.5.11 (2026-12-14)

### Features

#### Coordinate a local Flash project from its sidebar

Open `.roder/project` to share a component canvas and SQLite issue board with a persistent Roder coordinator. Choose its model and reasoning effort. Persistent mode follows up on Doing issues and contacted workers across sessions. Automatic reviews use model credits and default to 24 per UTC day per project while attached. Choose Workers only to disable issue checks or Pause to disable all automatic reviews.

## 0.5.10 (2026-12-14)

### Fixes

- Show live addition and removal counts and a rolling diff in Flash while patches stream. Recognize raw patch input as well as JSON.

## 0.5.9 (2026-12-14)

### Fixes

- Flash detects an existing Codex Desktop sign-in for local projects, even when the Windows app is absent from PATH.

## 0.5.8 (2026-12-14)

### Fixes

- Switch between bookmarked Flash threads by keyboard and see automatic local Git badges for linked worktrees, unmerged commits and unstaged files.

## 0.5.7 (2026-12-14)

### Fixes

- Give Flash plans a collapsible checklist and completion meter. Pin the current thread goal to the composer with status, full text and usage on hover.

#### Load Flash chart and card instructions on demand

Flash now points to the built-in `flash-a2ui` skill in the Roder system prompt. The agent can read A2UI 1.0 examples when a chart or card is needed. Ordinary turns no longer carry a copy of the format guide.

## 0.5.6 (2026-12-14)

### Fixes

- Show queued image attachments inline in Flash conversations after dispatch, with clickable previews and a filename fallback.

## 0.5.5 (2026-12-14)

### Fixes

- Run Roder Flash on Windows x64 from a portable ZIP with bundled themes.

## 0.5.4 (2026-12-14)

### Features

- Follow the system light or dark appearance in Roder Flash and separate sidebar sections with spacing instead of short divider lines.

### Fixes

- Smooth split-pane focus and composer transitions in Roder Flash, add Cmd+Enter to steer a running turn, and show accepted queued steers in the thread.

## 0.5.3 (2026-12-14)

### Fixes

- Flash now tells the Roder agent how to render inline A2UI charts and interactive cards on every turn, including resumed chats.
- Flash detects signed-in local Codex installations and adds browser sign-in, provider logos and compact model search to the command palette.
- Flash model search now combines model names, IDs, providers and effort levels, keeps matches in view and lets you replace the search with Select All.

## 0.5.2 (2026-12-14)

### Fixes

- Apply a new model immediately in Flash so closing the reasoning slider keeps the selected model.

## 0.5.1 (2026-12-14)

### Fixes

#### Preview Flash themes live before saving

Move through Change theme with the arrow keys, search or hover to preview colors. Press Enter or click a theme to keep it. Escape or clicking outside restores the previous colors.

## 0.5.0 (2026-12-14)

### Breaking Changes

#### Reduce memory and background activity in Roder Flash

Flash and its persistent daemon share event payloads across readers and reserve less memory for idle threads. Idle tabs wake on input and server activity. Streaming still saves every event, while the searchable history index catches up in batches and before reads.

Rust callers that name the event subscription type should use `roder_api::events::EventReceiver`. Its `recv` and `try_recv` methods return owned envelopes. Read-only consumers can use `recv_shared`. The native window input sender now uses Tokio's unbounded channel. The app-server wire format is unchanged.

### Fixes

#### Run Roder Flash on Linux with Ctrl shortcuts and clear startup errors for unavailable displays.

Flash also omits empty token counts when a streaming provider reports no usage.

#### Manage saved conversations from the Flash thread menu

Right-click a thread to rename, pin, fork, copy, archive or delete it, or open its project folder in Finder or Terminal. Move a local Roder conversation to a different project while keeping its history and draft. To hide it from the current project, choose **Remove from project**. Search for **Restore thread** in **⌘K** to bring it back.

#### Collapse progress in completed Flash turns

Flash keeps updates visible while a turn runs. Once it finishes, expand the elapsed time between the prompt and final answer to review progress and tool calls, including in reopened threads.

## 0.4.37 (2026-12-14)

### Fixes

#### Choose light and dark palettes from 19 VS Code-inspired theme families in Flash

Open Change theme and search by family to preview the background, accent and text colors.

## 0.4.36 (2026-12-13)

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

## 0.4.35 (2026-12-13)

### Fixes

#### Make Flash transcripts more compact and easier to scan

Web links have dotted underlines and a small arrow that stays out of copied text. Related tool calls share a single expandable summary, with integration names, command counts and visible failures.

## 0.4.34 (2026-12-13)

### Fixes

#### Slim down the Flash composer

Give the transcript more space, add native icon buttons with tooltips, and start or stop dictation from the composer. Keep the model and permission labels visible alongside the controls.

## 0.4.33 (2026-12-13)

### Features

#### Build the TUI independently of the app server

Move the shared client into `roder-app-client` so server-only changes no
longer require recompiling the TUI. Use `make install-fast` for incremental
local builds with less optimization. `make install` still builds for release.
Explicit `TuiApp` type annotations now require a client type, and remote
panel constructors take `Option<Arc<dyn RemoteHost>>`.

### Fixes

#### Refine the Flash composer and conversation view

Choose reasoning effort with a slider, switch models by family and review permission modes before applying one. Flash also clarifies workspace navigation, keeps your place when loading history, groups image previews and presents tool results with expandable details.

## 0.4.32 (2026-12-11)

### Fixes

#### Replace older Astra entries with GPT-6.3 Astra

Offer GPT-6.3 Astra in the built-in OpenAI, Codex, and OpenRouter model
catalogs in place of older Astra entries. Keep retired Astra routes out of
discovered and cached model lists. New CLI setups using OpenAI or Codex also
select GPT-6.3 Astra.

## 0.4.31 (2026-12-10)

### Fixes

- Open the Flash model picker while models load, switch models without redundant catalog lookups, and add 120 ms transitions to the model, command, and tab pickers.

#### Switch between local and SSH threads in Roder Flash

Flash has numbered horizontal tabs, keyboard navigation, and a Command-K picker for open tabs, recent remote workspaces, and SSH host aliases. Remote tabs attach to persistent Roder daemons using OpenSSH and restore their conversations when reopened.

## 0.4.30 (2026-12-10)

### Fixes

#### Work with files, models and follow-ups in Roder Flash

Flash has a workspace sidebar, a centered conversation and a compact composer. Pick files, search available models and reasoning levels, queue a follow-up with Return, or steer the active turn. File snapshots survive client restarts.

## 0.4.29 (2026-12-10)

### Fixes

#### Simplify tool calls in Roder Flash

Group consecutive tool calls into a compact activity summary. Expand a call inline to see its command, arguments and output. Running and failed calls show their status in the transcript.

## 0.4.28 (2026-12-10)

### Fixes

#### Resume long conversations with inline images in Flash

Render visible transcript rows on demand, restore embedded images when paging or reopening a thread, and keep image attachments with saved drafts. Drag images into Flash, click an image to enlarge it, or drag it to another application.

## 0.4.27 (2026-12-10)

### Features

- Add a native GPUI workspace with tabbed conversations and a persistent local app-server. Reattaching clients can recover outstanding questions and tool approvals.

## 0.4.26 (2026-12-10)

### Fixes

#### Remove the experimental Zerolang integration

Roder no longer ships the `roder zerolang` command, `zerolang_*` tools,
`zerolang` Cargo feature, or `zero-coder-edits` distribution profile. The
standalone Zero compiler and existing project files are unchanged.

## 0.4.25 (2026-12-10)

### Fixes

#### Remove Design Mode from Roder

The `design/*` app-server methods and notifications, `design_*` agent tools,
and `design` Cargo feature are no longer available. Existing user design
documents are left on disk.

## 0.4.24 (2026-12-09)

### Fixes

- Show the model display name and reasoning effort in the composer.

## 0.4.23 (2026-12-08)

### Fixes

#### Make fullscreen shell commands and arguments easier to read

Wrap long commands, put simple command chains on separate lines, and show
remaining tool arguments without repeating the command in JSON. Press `o`
in the detail view to jump straight to output.

## 0.4.22 (2026-12-08)

### Fixes

#### Keep typing responsive in long terminal sessions

Reuse the transcript layout while editing, jump directly to the visible rows,
and update the changed tail during streaming. Scrolling and mouse targeting
continue to work past 65,535 transcript rows.

## 0.4.21 (2026-12-08)

### Fixes

#### Show readable shell activity in the timeline

Collapsed command rows summarize common reads, searches, and listings instead of displaying shell syntax and timestamps. Expand a row to inspect the original command and its output.

## 0.4.20 (2026-11-30)

### Fixes

#### Use Claude Code's model catalog and support effort selection and steering

List the models and effort levels reported by the installed CLI, including
Fable when available, and send in-turn text corrections from Roder's composer.

## 0.4.19 (2026-11-30)

### Fixes

#### Architecture DRY refactoring, canonical ModelRef routing, unused crate removal, modularization, and fuzz testing

- Added `roder-http-kit` (pooled `reqwest::Client`, `HttpAuth`, `RetryAfter`, policy-driven JSON/SSE retry transport) and shared `roder-api` primitives (`SseDecoder`, `ToolNameMapper`, `classify_http_failure`/`scrub_secrets`, `ExtensionManifest::builder`).
- Introduced canonical `<backend>/<provider>/<model_id>` `ModelRef` identity across `roder-api`, `roder-config`, `roder-protocol`, `roder-core`, external backends, `roder-app-server`, `roder-cli`, and `roder-tui`, with `/model` and `/backend` cross-backend switching.
- Unified Chat Completions (`ChatCompletionsDialect`/`ChatCompletionsEngine`), OpenAI Responses (`ResponsesDialect`), Anthropic/Vertex SSE streaming, and Web Search (`HttpSearchProvider`) extensions onto shared dialect/transport abstractions and eliminated per-turn `reqwest::Client::new()` calls.
- Removed 6 unused or retired crates (`roder-inference`, `roder-memory`, `roder-thread-store`, `roder-ext-disk-context`, `roder-ext-task-subagent`, and the retired provider crate) and cleaned stale workspace references.
- Modularized monolith files across `roder-api`, `roder-core`, `roder-tools`, `roder-protocol`, `roder-config`, `roder-app-server` (`RpcRouter`), `roder-extension-host`, `roder-cli`, `roder-tui`, `roder-theme`, and extensions into smaller domain modules with deterministic fuzz/property tests and isolated TUI E2E tests.

## 0.4.18 (2026-11-30)

### Fixes

#### Open transcript links with Ctrl-click or Cmd-click

Assistant Markdown links now open their destination with a modifier-click, even
when the displayed label differs from the URL. The TUI also emits native
terminal hyperlinks, so terminals can handle the gesture themselves.

## 0.4.17 (2026-11-29)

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

## 0.4.16 (2026-11-29)

### Features

#### Show Roder thread titles and turn activity in Rex

Rex can show which Roder thread is open and whether a turn is working, waiting
for approval or an answer, finished, or failed.

### Fixes

- Enable proactive delegation in Agent Swarm mode independently of reasoning effort and guide workers toward coordinated, verified results.

#### Simplify the TUI composer and footer

Show agent count and shortcut hints alongside the model, and use a single
footer for turn activity without repeating the interrupt hint or event count.

## 0.4.15 (2026-11-29)

### Features

#### Built-in backend menu, working keymap overrides, and RODER_THEME

The Ctrl+P **Agent backend** menu now lists only backends compiled into the running binary, so the released build no longer offers Antigravity and then fails to start it. `TuiApp::with_available_agent_backends` sets the list.

`[tui.keymap]` overrides now drive live key handling for `palette/open` (default Ctrl+K, previously misreported as Ctrl+P) and `mode/cycle` (Shift+Tab). Unknown action ids, actions that cannot be rebound yet, and unparseable keys are reported as startup warnings instead of being dropped silently.

Themes can be pinned with `RODER_THEME` (the misspelled `ROADER_THEME` still works) or with `[tui.theme] active` in `~/.roder/config.toml`, which was documented but never read.

Docs now distinguish the Ctrl+K command palette from the Ctrl+P menu and list only the `[speed_policy]` keys that exist.

### Fixes

#### Welcome users to an empty terminal session

Show a brief welcome animation instead of an empty-transcript message in fresh
sessions. The decoration hides while composing and does not enter transcript history.

## 0.4.14 (2026-11-28)

### Features

#### OpenCode-style composer and Bypass as the default mode

The prompt composer is now a borderless tinted surface with a thick mode-colored left bar and a mode/model info line under the input. Roder now starts in Bypass mode unless `[policy_modes].default` or `--mode` says otherwise; Bypass is shown unlabeled and in neutral colors, while the former "Default" mode is labeled "Approve" and colored as an alternate mode. The bypass startup warning is now opt-in via `warn_on_bypass = true`.

## 0.4.13 (2026-11-28)

### Fixes

#### Copy Roder selections to the Rex client clipboard

Send mouse selections and `/copy` text through Rex to the clipboard on the device displaying the terminal.

## 0.4.12 (2026-11-28)

### Features

#### Run interactive Claude Code in the Roder conversation UI

Roder owns a hidden PTY and renders Claude Code's assistant text, tools,
permission requests, and supported questions in its ordinary chat UI.
Desktop clients use the same structured app-server conversation protocol.

Display Claude’s live working caption and token usage in Roder, and open its
native workflow and background subagent menus from slash commands.

## 0.4.11 (2026-11-27)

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

## 0.4.10 (2026-11-27)

### Features

#### Switch agent backends from the Ctrl+P menu

The Ctrl+P menu has a new **Agent backend** entry for Roder, Codex, and
Antigravity. Choosing a different backend restarts Roder with
`--backend <id>`, keeping your other flags (such as `--yolo` and
`--config-dir`) and dropping the backend-specific `--model` and `resume`
selections.

## 0.4.9 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

## 0.4.8 (2026-11-27)

### Fixes

#### Keep chat prompts readable on light terminal themes

Inherit the terminal background when its light/dark appearance is unknown,
instead of forcing a dark prompt surface. The bundled light theme now sets a
matching light prompt background.

## 0.4.7 (2026-11-27)

### Fixes

#### Keep Chrome pairing stable across Roder instances

Automatically assigned fallback ports on secondary Roder instances no longer
replace the saved browser-pairing endpoint. Explicitly pinned listeners retain
their existing endpoint-selection behavior.
Desktop browser tools identify an empty browser explicitly and create a real new
tab on CDP backends that support it. Electron's unsupported tab-creation response
now explains how to open the Browser pane or connect the Chrome extension.

## 0.4.6 (2026-11-27)

### Fixes

#### Cleaner tool rows in the timeline

Tool rows no longer show raw JSON while arguments are still streaming in.
Headline values such as `message`, `prompt`, and `goal` show without a `key=`
label, and `apply_patch` calls list their file operations.

The right-hand duration column now shows how long each tool ran (ticking live
while it runs) instead of the gap since the previous row, and is right-aligned
at a fixed width so timestamps and durations line up.

## 0.4.5 (2026-11-27)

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

#### Configure GPT and Codex context windows from TUI settings

Add a persisted numeric context-window setting, validation, and reset-to-default
action. Update the active model's context counter immediately after saving.

## 0.4.4 (2026-11-27)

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

## 0.4.3 (2026-11-26)

### Fixes

#### Keep prompts durable and thread history responsive

Record accepted prompts before interruptible execution and coordinate thread-list writes across processes. Bound hosted WebSocket backlogs, omit credentials from runner errors, and renew expired MCP sessions on the next request. Page terminal history on resume and preserve line endings when applying local and remote patches.

## 0.4.2 (2026-11-04)

### Fixes

#### Forward images through Chat Completions

Preserve user image URLs and inline base64 images in both Chat Completions
transports, and replay validated tool-result images after the complete batch
of tool responses in the shared streaming transport. Enable image input for
Hopper's built-in models.

`ChatMessage.content` is now a JSON value rather than a Rust string so it can
represent either text or multimodal content parts. Text-only wire messages
remain unchanged. Release compatible reverse dependencies together.

#### Add Hopper inference provider

Adds a first-class `hopper` provider for [Hopper](https://withhopper.com) using
its OpenAI-compatible Chat Completions API at `https://api.withhopper.com/v1`,
with `HOPPER_API_KEY` auth and built-in models `deepseek-v4.1-flash-1017`
(default) and `deepseek-v4.1-flash-1017-abliterated`: 1M-token context, tool calls and
DeepSeek thinking-mode efforts from `none` to `max`.

## 0.4.1 (2026-10-29)

### Fixes

#### Model picker lists configured providers only

The TUI model menu and command-palette model search now show models from providers that are signed in or have an API key, plus the active provider and Auto routing options. Unconfigured catalogs stay out of search. Set up more from the Providers menu.

#### TUI renders markdown tables as aligned columns

Assistant markdown pipe tables now render as aligned grids with a header rule, instead of raw `|` rows. Tables that do not fit the transcript width fall back to labeled rows so wrapping does not smash the columns together.

## 0.4.0 (2026-10-27)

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

### Features

#### Copy original responses and code blocks with the keyboard

Add a `/copy` source selection mode with keyboard navigation and exact source
copying independent of terminal wrapping. Preserve whitespace and line endings,
keep selection stable across streaming and resizing, and report clipboard
failures instead of displaying premature success.

#### Render local transcript image previews with Kitty and Sixel

Display attached, viewed, and generated local images in clipped transcript layout
rows on supported terminals. Decode and encode images on a bounded worker, limit
encoded input and raster sizes, reflow previews on resize, and retain metadata
fallbacks for unsupported terminals or invalid images. Preview pixels remain
separate from copyable message source. Multiplexers require explicit protocol
opt-in, and Kitty cleanup removes only Roder-owned image IDs.
Worker completions wake an idle UI, and popups suspend and clear image placements
before drawing so pixel payloads cannot overpaint dialogs.
Resolve local viewed-image paths against the authoritative thread workspace,
and do not interpret remote or unknown tool origins as host filesystem paths.

### Fixes

#### Retain prompts through admission and recover rejected steering safely

Gate queued input on pending starts, accepted receipts, unsettled settings, and
copy mode. Retain each request's exact prompt and attachments, recover a
definitively absent steer target once without clearing a newer turn, and preserve
unrelated queued inputs during manual retry. Ambiguous responses never trigger
an automatic resend. Scope queued/recoverable inputs to their original thread
and reconcile accepted receipts against persisted lifecycle evidence.
Keep the admission-time running lifecycle authoritative so a delayed task-start
event cannot overwrite a subsequent interrupt request.

## 0.3.10 (2026-10-26)

### Fixes

#### ACP session tools, controls, images and discovery

Support injected stdio and streamable HTTP MCP servers, image prompts, saved
session listing, model selection and durable session-specific permission modes.
Apply Paseo host instructions as thread developer instructions and restore
existing sessions with matching tool bindings. Close MCP connections on session
close and orderly CLI shutdown.

Native `thread/state` and `thread/set_mode` accept an optional `threadId` for
scoped mode access. Stdio MCP clients accept a working directory; HTTP MCP
clients expose explicit session shutdown.

## 0.3.9 (2026-10-26)

### Fixes

#### Render markdown links in the transcript

Assistant markdown now shows link labels instead of raw `[label](url)` syntax, and those destinations stay clickable.

## 0.3.8 (2026-10-25)

### Fixes

#### Refresh PNG, notification, and textarea dependencies

Update png, notify-rust, and tui-textarea to their current crates.io releases. PNG captures now treat an unbounded decoded size as too large.

## 0.3.7 (2026-10-25)

### Fixes

#### Support GPT Image 2.5 Flare and Sunburst

Add both GPT Image 2.5 models to the image catalog and make Flare the default
OpenAI image model across generation, editing, provider discovery, and the TUI
image command. Preserve explicit selection of older image models. Cover both
2.5 models and all six quality levels with offline HTTP regression tests.

Document that the API-key provider uses separate API billing, while Codex's
public subscription interface does not yet expose a verifiable 2.5 selector.

## 0.3.6 (2026-10-22)

### Fixes

#### Set inference service tiers per thread or turn

Accept `serviceTier` on `thread/start` and `turn/start`, and add
`thread/set_service_tier` to update or clear the persisted thread default.
Turn overrides take precedence over thread settings and provider config.
Thread read/list expose the persisted tier, and conversation forks inherit it.
Both SDKs expose creation defaults, per-turn overrides, and a thread setter.

## 0.3.5 (2026-10-17)

### Fixes

#### Keep concurrent subagent streams out of the main transcript

Route background agent reasoning, messages, tools, and lifecycle events to
independent transcripts instead of mixing their tokens and turn counters with
the parent. Press Left with an empty composer to open an agent overview, then
Enter to inspect one agent's read-only live transcript and Left or Escape to
return. Approval and input requests still use the normal dialogs.

#### Show rejected follow-up requests instead of silently discarding errors

Report background turn-start and steering request failures in the transcript,
retain the latest follow-up for `/retry`, and clear a stale working indicator
when the backend confirms that the exact turn being steered has already ended.
Late responses never reactivate completed turns or clear a newer active turn.

## 0.3.4 (2026-10-10)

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

## 0.3.3 (2026-10-10)

### Fixes

#### Keep the launching environment when roder respawns itself inside tmux

Inside tmux, roder restarts its pane once to enable extended key reporting.
`tmux respawn-pane` starts the new process with the tmux server's environment,
not the environment roder was launched with, so anything exported only in the
launching shell (provider API keys such as `OPENROUTER_API_KEY`, direnv or mise
values) was silently dropped and the relaunched TUI reported its credentials as
missing. The respawn now passes the full environment through explicitly.

## 0.3.2 (2026-10-07)

### Fixes

#### Align thread goals with Codex

Protect unfinished goals, support explicit model-requested pause, account in-flight
usage, enforce exhausted budgets, preserve stopped states when editing, and audit
completion and repeated blockers before ending autonomous goal work.
Automatic continuation preserves turn configuration and rechecks goal state
under turn admission to avoid racing a pause or user turn.
Conversation forks inherit the source goal snapshot after flushing usage.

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

## 0.2.2 (2026-09-29)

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

## 0.1.19 (2026-09-26)

### Features

#### Select Codex as a complete agent backend for Roder

Add an extension service for complete agent backends and a Codex app-server implementation. Roder app-server maps its thread, turn, streaming event, and approval APIs to Codex, so existing Roder clients and the TUI can use Codex as the agent runtime.

Refresh GPT-6 and Claude Opus 5.5/Sonnet 5 catalog entries and map Codex token usage into Roder's turn counters.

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

## 0.1.18 (2026-09-12)

### Features

- Add Codex-compatible local project hooks with lifecycle diagnostics and expandable TUI output.

### Fixes

#### Add Gemini 3.7 Flash and Grok 4.6 to provider model catalogs

Expose Gemini 3.7 Flash and Grok 4.6 through native, Cursor, xAI, SuperGrok,
and OpenRouter integrations with provider-specific context windows and
reasoning controls. Retire Grok 4.5 and Grok Build from active catalogs.

#### Repair three stale TUI tests. The slash-command catalog gained `/ultra` without

its expected list being updated, and two transcript-action tests asserted a
policy mode that blocks process spawning — no such mode exists any more, and
both branches they covered are already tested elsewhere.

## 0.1.17 (2026-08-06)

### Fixes

#### Fix Shift+Enter newline in the composer

Make Shift+Enter insert a newline instead of submitting. Inside tmux, enable
CSI-u extended keys (respawning the pane once when needed) so the terminal can
distinguish Shift+Enter from Enter. Also accept Ctrl+J and Alt+Enter as newline
fallbacks when the terminal cannot report modifiers.

## 0.1.16 (2026-08-05)

### Features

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

## 0.1.15 (2026-08-03)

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

## 0.1.14 (2026-07-23)

### Fixes

#### Add DeepSeek Platform inference provider

Adds first-class `deepseek` provider support labeled "DeepSeek Platform", using
DeepSeek's OpenAI-compatible Chat Completions API at `https://api.deepseek.com/v1`
with `DEEPSEEK_API_KEY` auth and built-in models `deepseek-chat`,
`deepseek-reasoner`, `deepseek-v4-flash`, and `deepseek-v4-pro`.

## 0.1.13 (2026-07-21)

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

## 0.1.12 (2026-07-21)

### Fixes

#### Fix provider compaction thrashing and show token/duration summaries

Persist OpenAI/Codex compaction items as soon as the stream emits them so a
later SSE decode failure cannot drop the boundary and re-compact every round.
Surface before/after estimated tokens and elapsed time in the TUI and
app-server item stream.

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

## 0.1.11 (2026-07-10)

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

## 0.1.10 (2026-07-07)

### Fixes

#### Make provider browser auth robust on WSL and add Kimi Code API key login

Print auth URLs before opening browsers, fall back to WSL-friendly browser commands, and allow `roder auth login kimi-code --api-key [KEY]`.

## 0.1.9 (2026-06-30)

### Fixes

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

## 0.1.8 (2026-06-26)

### Features

#### Live agent_swarm progress in the timeline

Render a live "swarm: N/total done" tick on the `agent_swarm` tool row while the
swarm is running, fed by `AgentSwarmProgress` events, instead of an empty row
until the final result. Once the `<agent_swarm_result>` arrives, the row swaps to
the existing compact child grid. When any children fail or abort, the live line
also shows the `(ok, failed, aborted)` breakdown.

#### Prompt to switch policy mode when entering agent-swarm

When agent-swarm mode is enabled from an approval-gating policy mode
(`Default` or `Plan`), the TUI now offers a one-key confirm dialog to switch to
`Accept All` so swarm children don't each stall on a separate tool approval
(roadmap 104, Task 4). Confirming maps to the existing `thread/set_mode`
(`Accept All`); declining keeps the current mode and explains that children will
wait for per-tool approval. Non-gating modes (`Accept All`, `Bypass`) and any
already-open modal suppress the prompt.

### Fixes

#### Per-thread agent-swarm mode

Scope agent-swarm mode to a single thread instead of the whole runtime (roadmap
104 follow-up), so toggling swarm mode on one thread no longer leaks the swarm
reminder into other threads sharing the runtime — aligning swarm mode with the
per-thread `thread/*` contract.

The runtime keeps a per-thread override map alongside the global default
(mirroring the team per-member policy-mode idiom): `set_agent_swarm_mode_for_thread`
stores the override and emits `AgentSwarmModeChanged` with the real `thread_id`,
and `effective_agent_swarm_mode_for_thread` resolves the per-thread override or
falls back to the runtime-global default; the turn loop now consults it. The
`thread/set_agent_swarm_mode` app-server method gains an optional `threadId`
(present -> per-thread, absent -> global, preserving legacy behavior) echoed back
in the result, and the TUI passes its current thread id. `settings/get` continues
to expose the global default. Covered by runtime unit tests (per-thread
isolation, off-override-wins, real-thread-id event) and an app-server e2e test.

## 0.1.7 (2026-06-26)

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

#### Render agent_swarm results as a compact child grid

The TUI timeline now renders an `agent_swarm` tool call with a compact swarm
summary line (`swarm: completed: 2, failed: 1`) grouped under the tool call, and
per-child outcome/item/agent-id rows when expanded, instead of the raw
`<agent_swarm_result>` XML block (roadmap 104, Task 5). Live per-child progress
continues to surface through the existing subagent trace surface.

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

#### Cursor fast variants, reasoning params, and stable conversation ids

Expose `composer-2.5-fast` and `gpt-5.5-fast` as first-class catalog models, encode AgentService `fast`/`effort`/`thinking` params from Roder reasoning config, reuse a stable per-thread Cursor `conversation_id`, and open the reasoning submenu when selecting Cursor models that advertise effort options.

## 0.1.6 (2026-06-26)

### Fixes

#### Fix needing a second Ctrl+C to exit a live Claude Code session

Interrupt any in-flight turn during TUI teardown and exit the process cleanly
once the terminal is restored, so a single Ctrl+C fully exits even when an
in-process provider (e.g. Claude Code) has spawned a CLI subprocess whose
runtime tasks would otherwise block shutdown.

## 0.1.5 (2026-06-25)

### Features

#### Render an interactive selection dialog for `request_user_input`

The TUI previously only logged a system line when the model called the
interactive `request_user_input` survey tool, so the question and its options
were never shown and the blocked turn appeared to hang. The TUI now opens a
modal selection dialog listing each option with its description, lets you
navigate with the arrow keys (or `Ctrl+J`/`Ctrl+K`), jump with number keys
`1`-`9`, confirm with `Enter`, and skip with `Esc`. Confirming sends
`thread/resolve_user_input` with the chosen option label keyed by question id;
multi-question surveys are answered one at a time and accumulated before
resolving. The turn timer pauses while the dialog is open and resumes once it is
resolved, and a survey with no answerable options resolves immediately so the
turn never hangs.

The local mock inference provider now also drives `request_user_input` when a
user message contains `FAKE_REQUEST_USER_INPUT`, so the selection dialog can be
exercised end to end without a live provider.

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

#### Show full provider error response body in the timeline detail popup

Chat Completions provider errors (e.g. Synthetic 502 Bad Gateway) previously
discarded the response body entirely and showed only a generic hint like
"provider server error; response body redacted". Now the error includes the
full response body after a separator, so clicking the error row (or pressing
Enter on it) opens the existing tool-detail popup with the complete provider
response text — the same popup used for shell output and file edits.

The auth credential (bearer token or api-key header value) is scrubbed from
the body before it enters the error message, so the popup is safe to share.
Bodies are capped at 4 KB to avoid unbounded error messages.

The TUI also makes `Error` timeline items selectable and clickable, routes
Enter on a selected error row to the detail modal, and renders the popup with
an "error details" title and "Response body" label when the source is a
provider error rather than a shell command.

### Fixes

- Stabilize Roder startup, streaming responses, and provider behavior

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

## 0.1.2 (2026-06-16)

### Fixes

- Improve context compaction across phases 2–4: prune old tool outputs before full compaction, add LLM state-snapshot summarization with verify/reject, hysteresis coalescing, `/compact` via `thread/compact`, `context.compaction_skipped` metrics, and a Grok-style loop regression fixture. Phase 1 fixes remain: compaction boundary on load, once-per-turn guard, ProviderMetadata exclusion from token estimates, and suffix retention from the last user message.

## 0.1.1 (2026-06-15)

### Features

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

#### Roadmap orchestration dashboard and multi-worker fan-out

Redesign the roadmap TUI workspace as an orchestration dashboard with progress
header, status strip, tree-style worker rows, and windowed scrolling. Add
orchestrator prompt rules in `roder-roadmap` and fan-out controls in the TUI:
`S` spawns up to eight workers across ready tasks and `s` spawns one for the
focused task.

### Fixes

- Put Models first in the Ctrl+P menu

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

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.
