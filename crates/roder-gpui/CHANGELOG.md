## 0.1.94 (2027-01-02)

### Fixes

#### Show SuperGrok as Grok Build and make its sign-in more reliable

- The SuperGrok provider is now shown as Grok Build. Its id is still `supergrok`, so saved settings and threads keep working, and `grok-build` is accepted too.
- If you have not signed in to it in Roder, Roder uses the Grok Build CLI's sign-in when that is an xAI account. It only reads that sign-in. Grok Build sign-ins through Cursor still need `roder auth login supergrok`.
- The saved sign-in is now readable only by you.
- Several Roder processes no longer refresh the sign-in at the same time, which could sign you out.
- When xAI rejects a token early, Roder refreshes it and retries instead of failing the turn.
- Sign-in and refresh requests now time out instead of hanging.

## 0.1.93 (2026-12-27)

### Fixes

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

## 0.1.92 (2026-12-27)

### Fixes

#### Let edits delete text, and keep output when a command times out

- `edit` and `multi_edit` accept an empty `new_string`, so agents can delete text. `write_file` can write
  an empty file, and other tools can take blank values. Roder used to reject these calls before they ran.
- When a local shell command times out, the agent now sees what it printed before the timeout.
- `roder exec` no longer sometimes crashes at the end of a run when its output has been closed.

## 0.1.91 (2026-12-27)

### Fixes

#### Move to roder-config and roder-core 0.8

These releases use the 0.8 config and core crates, which drop the "workflow" trigger word. In Flash, prompts that mention "workflow" are sent normally; use `/workflow <task>` to plan one.

## 0.1.90 (2026-12-24)

### Fixes

#### Publish Flash for Linux again

Linux archives and packages were missing from Flash releases since December 14 because a release test only recognized the dark title bar. The test now accepts the light one too.

## 0.1.89 (2026-12-24)

### Fixes

#### Name long commands, and other display fixes

- Rows for long shell commands no longer show just **Run**. Commands over 500 characters lost their text
  before they reached the screen.
- Thinking blocks no longer end with extra blank lines.
- The rows in the context popup now add up to the total. Input read from cache is listed separately,
  since it is part of the other rows.
- If the chosen web search provider has no API key, Roder says at startup and in the menu that search
  is off.

## 0.1.88 (2026-12-23)

### Fixes

#### Show what shell commands do

Shell rows now name the files a command reads and the patterns it searches for, even when it starts with
`cd`, prints headings or loops over files. For example, `cd app && cat a.rs; sed -n 1,40p b.rs` shows as
`Read a.rs, b.rs:1–40` instead of `Run commands cd, cat +1 more`.

Commands that change something lead with that: `Run cargo test`, `Edit a.rs`, `Write notes.md`.

## 0.1.87 (2026-12-23)

### Fixes

#### Use a 500K context window for Claude models

Claude models on Anthropic and Claude Code now work to a 500,000-token context window, the same as
GPT and Codex models. Before, Roder showed 1M, while Claude Code compacted at its own limit.

The setting in Settings > Context window now covers Claude too. Set it to 1000000 to use the full
window.

## 0.1.86 (2026-12-23)

### Fixes

#### Manage local Git branches from Flash

Click the folder branch or use the command palette to switch branches, view changes against base, pull, sync or rebase. Flash checks for local changes and previews targets before updating history or pushing.

#### Run Flash Project work autonomously

Inherit Flash's bypass policy for coordinator messages, worker assignments and automatic reviews. Avoid routine confirmation requests and leave outstanding prompts untouched.

## 0.1.85 (2026-12-23)

### Fixes

#### Keep separate assistant messages apart in Flash

Two assistant messages in a row no longer run together as one sentence while a reply is streaming. This
mostly showed up with Claude Code, when it looked up tools between the two messages.

## 0.1.84 (2026-12-22)

### Features

#### Drag a sidebar thread or terminal into a split

Drag any thread or terminal from the Flash sidebar onto a pane to open it in a split. The highlighted half shows whether it opens on the left, right, top or bottom. A thread that is already on screen moves to the new position.

## 0.1.83 (2026-12-22)

### Fixes

#### Open new Flash terminals in a split

A new terminal now opens in a split below the chat instead of replacing it. If a terminal is already focused, the new one opens to its right.

## 0.1.82 (2026-12-22)

### Fixes

#### Show new threads at the top of the Flash sidebar

A new thread now appears first in the project's thread list instead of below every open thread, including when you have reordered threads by hand. Bookmarked and automated threads keep their own sections above it.

## 0.1.81 (2026-12-22)

### Features

#### Ask a thread to do something on a schedule

Say "do this every 2 hours" or "check CI every weekday at 9" in a Roder Flash thread. Roder saves the schedule with the thread, runs it in the same conversation even with the window closed, and moves the thread to an **Automations** section in the sidebar. Pause or remove it from the thread's menu. The automations API also now opens its default store instead of failing on an unexpanded `~`.

## 0.1.80 (2026-12-22)

### Features

#### Set up computer use from a failed action or the command menu

When macOS blocks a desktop action, Flash now shows **Set up computer use** beside it. The same dialog is in the command menu (⌘K). It requests Accessibility and Screen Recording, checks whether this project's server has them, and restarts the server and reopens your threads when it needs to.

## 0.1.79 (2026-12-22)

### Fixes

#### Wrap long issue titles in the Flash Project panel

Long issue titles now wrap beside the status menu instead of running underneath it and off the edge of the panel.

## 0.1.78 (2026-12-20)

### Features

- Show pull requests, generated images and file changes from the current thread in Roder Flash's Details menu.

## 0.1.77 (2026-12-20)

### Fixes

- Launch the macOS Flash server as a separate helper so Finder can reopen Flash while a workspace stays running.

## 0.1.76 (2026-12-19)

### Fixes

- Choose GPT-6.3 Astra Persistent directly from the model picker on OpenAI and Codex connections that advertise persistent reasoning.
- Keep the active prompt and matched tool calls across local context compaction and restart. Cover the entire older history when summarizing, including when the summary request exceeds the model window.
- Set up Chrome from Flash browser activity or the command palette. Flash verifies and unpacks the extension, guides you through Chrome approval, and pairs with the local project without copying a token.
- Keep Flash follow-ups and attachments until their turns finish successfully. Pause for review after failures, group repeated errors, and show stepped questions with custom answers above the composer. Support Boat terminals and simplify image and change previews.
- Open Roder settings directly from a Flash chat with Cmd+, on macOS or Ctrl+, on Windows and Linux.
- Fade clipped messages gently into the status line and composer while scrolling, keeping the latest reply fully visible at the bottom.
- Show consecutive image views side by side under one counted heading in Flash, with individual previews and tool details.

#### Pause and resume goals from the Flash goal bar

Use the pause or play button beside the edit pencil without opening the goal editor.

#### Pair Roder Mobile from the Flash command palette

Choose Quick Connect Mobile, select a trusted local or Tailscale address,
and scan the QR code in Roder Mobile. Stop sharing revokes the mobile link
and closes connections without changing the browser extension pairing.

## 0.1.75 (2026-12-15)

### Fixes

#### Rebuild Flash for Mac with restored thread scrolling

This build brings the full-thread scrollbar and earlier history prefetch
to the Mac updater after the previous Mac package was skipped.

## 0.1.74 (2026-12-15)

### Fixes

#### Keep the Flash scrollbar sized for the whole thread after restart

Flash remembers transcript height at the current pane width and uses stored
message counts to estimate unloaded history. Scrollbar jumps can reach earlier
pages without moving the viewport to each intermediate page.

## 0.1.73 (2026-12-15)

### Fixes

#### Flash always runs tools in Bypass mode, including in resumed threads. Use `roder --mode default` in the terminal for approval prompts.

Removed the Plan permission mode, its exit tool and RPC, and the corresponding SDK APIs. Saved Plan settings fall back to Default outside Flash. Task plans and plan reviews remain available.

#### Reload Flash automatically after Mac updates

Flash reopens the workspace after a verified update while the daemon continues active turns and queued work. Reload waits for integrated terminals to close and leaves transcript recordings uninterrupted.

## 0.1.72 (2026-12-15)

### Fixes

#### Refresh the Roder Flash Mac build with persistent projects

Open the pinned project in a local folder to track issues, review worker
threads, and configure the model and automatic review budget.

## 0.1.71 (2026-12-15)

### Fixes

#### Scroll beyond the last message in Flash

Scroll up to 60% of the pane height past the last message without moving the composer or adding permanent space to new conversations.

## 0.1.70 (2026-12-15)

### Fixes

#### Dictate into Flash with your ChatGPT sign-in

Use a configured speech provider independently of the chat model. Flash now records directly on macOS, shows microphone levels, and lets you confirm or cancel before transcribing into the draft.

## 0.1.69 (2026-12-15)

### Fixes

- Offer Persistent reasoning for GPT-6.3 Astra in Roder and Flash, preserving server timing across tool calls.

## 0.1.68 (2026-12-15)

### Fixes

- Show the Flash composer immediately when switching projects, tabs or split panes.

## 0.1.67 (2026-12-15)

### Fixes

- Dock plan progress in the Flash toolbar and show steps only on request.

## 0.1.66 (2026-12-15)

### Features

- Edit, pause, resume or clear a goal directly from the Flash composer without disturbing a message draft.

## 0.1.65 (2026-12-15)

### Fixes

#### Open Windows projects in File Explorer or PowerShell, copy PowerShell resume commands for local threads and keep Git origin checks from opening a console.

Wait for the local Codex sign-in check before offering sign-in options during setup.

## 0.1.64 (2026-12-15)

### Fixes

- Build an x64 Microsoft Store package for Roder Flash

## 0.1.63 (2026-12-15)

### Fixes

- Inspect an indented Chrome page outline, target controls by role and accessible name, reload a tab, and wait for visible or hidden elements in Flash.
- Match the bookmark picker to the active Flash theme and tab highlights.

## 0.1.62 (2026-12-14)

### Features

- Show Chrome actions and the latest visible tab preview in Flash. Start Chrome in Control mode and respect the extension's site permissions.

### Fixes

- Use Chrome captions, staged uploads, site downloads, and optional history and bookmark access from Flash.

## 0.1.61 (2026-12-14)

### Fixes

- Click a local file link to save a copy, Command-click or Ctrl-click to reveal files outside the project, and Shift-click to copy the path.

## 0.1.60 (2026-12-14)

### Fixes

- Sign back in to Claude Code from Flash after a local OAuth session expires.

## 0.1.59 (2026-12-14)

### Fixes

- Give the Flash bookmark picker a Frost finish with softer selection and larger project paths.

## 0.1.58 (2026-12-14)

### Fixes

- Show draft attachments in a single horizontally scrollable row in Flash, with a trash button for each attachment.

## 0.1.57 (2026-12-14)

### Features

- Set up Mac permissions and start a Codex, Claude Code or other provider session from Roder Flash.

### Fixes

- Remove the permissions switch from the Flash composer without changing how approvals work.

## 0.1.56 (2026-12-14)

### Fixes

- Keep incoming messages in order while context compaction finishes instead of cancelling and restarting it for each new message.

## 0.1.55 (2026-12-14)

### Fixes

- Show Flash compaction status and elapsed time with subtle monochrome icons in the conversation divider.

## 0.1.54 (2026-12-14)

### Fixes

- Show context compaction as a single updating divider in Flash, with before and after token counts and elapsed time instead of repeated System messages.

## 0.1.53 (2026-12-14)

### Fixes

- Name new Flash conversations with concise task titles instead of clipped opening prompts. Update the sidebar and bookmarks in the background while preserving manual names.

## 0.1.52 (2026-12-14)

### Fixes

- Install Roder Flash on Windows x64 with a per-user setup wizard, Start menu shortcut and uninstaller.

## 0.1.51 (2026-12-14)

### Fixes

- Guide agents to inspect live app and Simulator windows with built-in computer use when enabled. Filter windows by app or title, keep window IDs inline on busy desktops, and report missing macOS permissions.

## 0.1.50 (2026-12-14)

### Fixes

- Fit the entire image inside inline previews without cropping or stretching tall screenshots.

## 0.1.49 (2026-12-14)

### Fixes

- Open image thumbnails and tool results in the system's default image viewer instead of a separate Flash window.

## 0.1.48 (2026-12-14)

### Fixes

- Give Flash conversations more space between lines, paragraphs and tool summaries. Highlight the composer when dragging files or chat images over it.

## 0.1.47 (2026-12-14)

### Fixes

- Press Ctrl+M in Flash to open model search directly for the active chat.

#### Connect the project inspector to Flash chat tabs

Use the chat controller for opening the project manager and resuming automatic reviews when projects also contain terminal tabs.

## 0.1.46 (2026-12-14)

### Fixes

- Press Cmd+R to rename the focused thread or terminal in Flash.

## 0.1.45 (2026-12-14)

### Features

#### Coordinate a local Flash project from its sidebar

Open `.roder/project` to share a component canvas and SQLite issue board with a persistent Roder coordinator. Choose its model and reasoning effort. Persistent mode follows up on Doing issues and contacted workers across sessions. Automatic reviews use model credits and default to 24 per UTC day per project while attached. Choose Workers only to disable issue checks or Pause to disable all automatic reviews.

## 0.1.44 (2026-12-14)

### Features

- Open interactive terminals as regular Flash tabs and split them alongside conversations.

## 0.1.43 (2026-12-14)

### Fixes

- Split right or down from a sidebar thread's context menu in Flash.

## 0.1.42 (2026-12-14)

### Fixes

- Show live addition and removal counts and a rolling diff in Flash while patches stream. Recognize raw patch input as well as JSON.

## 0.1.41 (2026-12-14)

### Fixes

- Press Ctrl+P to search and switch open threads across projects in a Flash window.

## 0.1.40 (2026-12-14)

### Fixes

- Flash detects an existing Codex Desktop sign-in for local projects, even when the Windows app is absent from PATH.

## 0.1.39 (2026-12-14)

### Fixes

- Switch between bookmarked Flash threads by keyboard and see automatic local Git badges for linked worktrees, unmerged commits and unstaged files.

## 0.1.38 (2026-12-14)

### Fixes

- Prevent background commands from flashing console windows in Flash on Windows 11 24H2 and newer.

## 0.1.37 (2026-12-14)

### Fixes

- Mark individual Flash threads with persistent Worktree, Unmerged and Unstaged badges from the Work labels menu.

## 0.1.36 (2026-12-14)

### Fixes

- Give Flash plans a collapsible checklist and completion meter. Pin the current thread goal to the composer with status, full text and usage on hover.

#### Load Flash chart and card instructions on demand

Flash now points to the built-in `flash-a2ui` skill in the Roder system prompt. The agent can read A2UI 1.0 examples when a chart or card is needed. Ordinary turns no longer carry a copy of the format guide.

## 0.1.35 (2026-12-14)

### Fixes

- Show queued image attachments inline in Flash conversations after dispatch, with clickable previews and a filename fallback.

## 0.1.34 (2026-12-14)

### Fixes

- Hide raw search citation markers in Flash replies and fade in the work summary without clipping its text.

## 0.1.33 (2026-12-14)

### Features

- Run Roder Flash on Windows x64 from a portable ZIP with bundled themes.

## 0.1.32 (2026-12-14)

### Fixes

- Animate visible work folding into the "Worked for" disclosure when a turn finishes or progress is manually collapsed. Respect Reduce Motion.

## 0.1.31 (2026-12-14)

### Fixes

- Hover over a Flash project tab to see open threads and jump directly to a running conversation or pending request.

## 0.1.30 (2026-12-14)

### Fixes

- Animate new follow-ups rising from the Flash composer into the queue, respecting reduced motion and manual scrolling.

## 0.1.29 (2026-12-14)

### Fixes

- Group split threads together in pane order at the top of the Flash sidebar, including bookmarked threads.

## 0.1.28 (2026-12-14)

### Fixes

- Show the native macOS glass background between split panes while keeping conversations opaque.

## 0.1.27 (2026-12-14)

### Fixes

- Hide the Flash conversation scrollbar when idle and reveal it while scrolling, hovering over the edge or dragging.
- Follow the system light or dark appearance in Roder Flash and separate sidebar sections with spacing instead of short divider lines.
- Show a spinner beside running threads and their project tabs in Roder Flash, with a static indicator when Reduce Motion is enabled.
- Smooth split-pane focus and composer transitions in Roder Flash, add Cmd+Enter to steer a running turn, and show accepted queued steers in the thread.

## 0.1.26 (2026-12-14)

### Fixes

- Match the height of the selected project tab to the navigation and action controls in Flash.

## 0.1.25 (2026-12-14)

### Fixes

- Flash now tells the Roder agent how to render inline A2UI charts and interactive cards on every turn, including resumed chats.
- Flash detects signed-in local Codex installations and adds browser sign-in, provider logos and compact model search to the command palette.
- Flash model search now combines model names, IDs, providers and effort levels, keeps matches in view and lets you replace the search with Select All.

## 0.1.24 (2026-12-14)

### Fixes

- Launch Flash on Linux with `roder-flash [PROJECT]` or `roder flash [PROJECT]`. Both commands support `--help` and `--version` without a display.
- Apply a new model immediately in Flash so closing the reasoning slider keeps the selected model.
- Drag a pane’s grip onto another pane to swap their positions. Only the focused pane shows the composer, which slides into view when focus changes.

## 0.1.23 (2026-12-14)

### Features

#### Preview Flash themes live before saving

Move through Change theme with the arrow keys, search or hover to preview colors. Press Enter or click a theme to keep it. Escape or clicking outside restores the previous colors.

## 0.1.22 (2026-12-14)

### Fixes

#### Show progress while Flash checks for updates, downloads, verifies and installs the Mac app

Manual checks now explain when a newer release has no Mac download yet.

## 0.1.21 (2026-12-14)

### Features

- Run Roder inside ComputeSDK sandboxes and attach Flash over the private RPC stream. Manage sandbox lifecycles through MCP and use the remote workspace for agent work.

## 0.1.20 (2026-12-14)

### Features

- Manage a local API key and ComputeSDK cloud sandboxes in Flash and use them from chat through the built-in flash-sandboxes skill and MCP tools.

#### Connect Flash to Boat and SSH machines

Choose **Sandboxes → Boat** from the project switcher to sign in, manage private machines, and attach a Flash workspace. Set up the current GitHub project on a Boat machine or SSH host without copying local credentials.

### Fixes

- Add window controls, title bar dragging and resizing on Linux desktops that leave the frame to Flash.
- Check native X11 window controls when testing Linux Flash release archives.

#### Run Roder Flash on Linux with Ctrl shortcuts and clear startup errors for unavailable displays.

Flash also omits empty token counts when a streaming provider reports no usage.

#### Color-code Flash projects and threads

Right-click a project tab or a thread in the sidebar or recent list to pick a color. Labels stay with each project and thread when you reorder them or restart Flash. Choose the same color again to remove it.

#### Extend the Flash scrollbar to the bottom of the window

The conversation scrollbar now runs alongside the composer. Click or drag at the bottom to return to the latest message.

#### Give Flash a glass title bar on macOS

Flash uses native Liquid Glass on macOS 26 and newer, with a blurred title bar on earlier versions. The conversation and composer stay opaque. Reduce Transparency or Increase Contrast keeps the entire bar solid.

#### Resume recent conversations from a new Flash thread

New threads show the current project, folder and Git branch, plus up to five recent conversations from that project. Select a conversation to resume it without opening the sidebar.

#### Reduce memory and background activity in Roder Flash

Flash and its persistent daemon share event payloads across readers and reserve less memory for idle threads. Idle tabs wake on input and server activity. Streaming still saves every event, while the searchable history index catches up in batches and before reads.

Rust callers that name the event subscription type should use `roder_api::events::EventReceiver`. Its `recv` and `try_recv` methods return owned envelopes. Read-only consumers can use `recv_shared`. The native window input sender now uses Tokio's unbounded channel. The app-server wire format is unchanged.

#### Preview Flash threads from the top-left corner

Hover over the sidebar arrow below the project tabs to see a floating thread list. It slides away when you leave and respects Reduce Motion on macOS.

#### Work in multiple Flash threads side by side

Split a thread to the right with ⌘D or below with ⇧⌘D. Each pane has its own conversation, composer and scroll position. Drag dividers to resize, zoom a pane with ⇧⌘Return, and reopen Flash to restore the layout. Project and thread bookmarks now use ⇧⌘B and ⌥⌘B.

On macOS, ⌥⇧⌘[ and ⌥⇧⌘] now reorder the current thread without moving its project tab.

#### Give submitted messages more room in Flash

Sent messages have more padding inside the bubble and extra space above and below it to separate them from replies.

#### Give Markdown tables more room in Flash

Added more space between tables and surrounding text and increased vertical padding inside each row.

#### Manage saved conversations from the Flash thread menu

Right-click a thread to rename, pin, fork, copy, archive or delete it, or open its project folder in Finder or Terminal. Move a local Roder conversation to a different project while keeping its history and draft. To hide it from the current project, choose **Remove from project**. Search for **Restore thread** in **⌘K** to bring it back.

#### Close the gap below the project tabs when scrolling

The space above the first message now scrolls away with the conversation.

#### Give conversations more room above the Flash composer

Removed the turn counter and navigation buttons above the composer. Hover over the marks on the left to preview turns or use ⌘⌥↑ and ⌘⌥↓ to move between them.

#### Collapse progress in completed Flash turns

Flash keeps updates visible while a turn runs. Once it finishes, expand the elapsed time between the prompt and final answer to review progress and tool calls, including in reopened threads.

## 0.1.19 (2026-12-14)

### Features

#### Choose light and dark palettes from 19 VS Code-inspired theme families in Flash

Open Change theme and search by family to preview the background, accent and text colors.

## 0.1.18 (2026-12-13)

### Features

#### Render interactive A2UI surfaces natively in Roder Flash

Use the new roder-a2ui crate to render CopilotKit v2 operations and bind form controls to a surface data model. Flash renders a2ui blocks in replies and puts requested actions in the composer for review.

## 0.1.17 (2026-12-13)

### Fixes

#### Find skills, plugins and files in the Flash composer

Type `$` to search skills or `@` to find installed plugins and workspace files. Browse suggestions with the arrow keys and insert a match with a click, Tab or Return. Escape keeps the typed text. Completion preserves surrounding spaces and ignores prices and email addresses.

#### Show live FPS and frame timing in Roder Flash

Toggle the counter in the View menu to see workspace redraws per second and the longest gap between redraws.

#### Scroll continuously through long Flash conversations

Flash loads older messages as you scroll up and keeps your place and text selection as they arrive. Tighter spacing lets you see more messages, tool calls and threads at once. Drag the scrollbar to move through loaded history, or hover over the marks on the left to preview a turn and click to jump. The counter shows your current turn and how many are loaded.

Use **⌘⌥↑** and **⌘⌥↓** to step between turns. **⌘Home** jumps to the beginning, **Esc** cancels the jump, and **⌘End** follows the latest reply. Flash reuses unchanged messages when editing or streaming, and both Flash and the terminal insert older history in batches.

#### More compact conversations in Roder Flash

Flash uses smaller text across messages, the composer and controls. Markdown tables have aligned columns, clear headers and tab-separated copying. Lists wrap under their text and keep nested items indented. Code blocks highlight common languages, and wide code and tables scroll sideways within the conversation.

#### Keep model changes out of the Flash conversation

Changing the model or reasoning effort updates the composer without adding a System message to the thread. Flash still shows errors when a change fails.

#### Keep opening projects when the macOS file picker is unavailable

Flash now offers a built-in picker if the system dialog fails during first launch, project selection or file attachment. You can also paste a local folder path into **⌘K** or drag folders onto the project tabs. Local builds leave running Flash windows on their original app bundle.

#### Organize Flash by project

Open local folders and SSH workspaces side by side. Drag project tabs to reorder them, bookmark projects for quick access, and use the collapsible sidebar to switch between open and recent threads in the active project. Flash restores the layout, selected threads and drafts on relaunch. The conversation no longer repeats the project name and branch above messages.

#### Drag queued follow-ups into order in Flash

Flash shows queued messages and image thumbnails just above the composer. Drag a message to reorder it or use the **…** menu to edit or move it. Its attachments move with it, and the daemon keeps the new order when you close Flash. Steer or delete a follow-up directly from its row.

#### Resume queued Flash messages after a restart

Flash restores each thread’s queued messages, attachments and ordering when you reopen it. The daemon also recovers pending work after a restart. If delivery was interrupted before it could be confirmed, the message stays visible for review so it isn’t automatically sent twice.

#### Choose a theme from ⌘K in Flash

Search for **Change theme** to browse colors and select a theme with the keyboard or mouse. Flash includes ten built-in themes and remembers the selection. Changing themes keeps unsent drafts and selections intact.

#### Keep the workspace visible behind the Flash command palette

Press Command-K to search without losing sight of the current thread or draft. On Apple silicon Macs, search for `update` to check for a new version of Flash or restart when one is ready.

#### Highlight the selected project tab in Roder Flash

The active tab has a softly lit border and a brief glint that respects Reduce Motion. Hold Command to see project numbers or right-click a tab to bookmark, move or close it.

#### Follow turn progress above the Flash composer

Flash shows a short reasoning summary or progress caption above the input while a turn runs. Reasoning stays out of the conversation, including when you reopen a thread. A subtle sheen moves across the text until work pauses or finishes, and respects Reduce Motion. The terminal and Flash can now recognize headings that arrive across multiple streaming updates.

While you read earlier messages, a down arrow appears beside the composer in the bottom-right corner. Click it to return to the latest reply.

#### See which Flash threads need attention

Flash marks unread replies with a blue dot and shows **Needs approval** or **Needs answer** beside pending requests. Click a project indicator or press **⌘⇧U** to jump to the thread. Unread replies stay marked across restarts.

#### Bookmark and reorder threads in Roder Flash

Drag threads to arrange them and bookmark favourites at the top of each project. Collapse the sidebar with Command-B, then hover over its button or the left edge to switch threads without moving the conversation.

#### Recover closed drafts and edit queued messages in place

New project tabs start with the thread sidebar closed. Flash remembers each tab’s choice across restarts and preserves unsent text and attachments when you close a thread. Search for a draft, a bookmarked thread or a recent conversation with **⌘K**. Exact SSH aliases take priority over partial host matches.

Edit a queued message without losing its position. Save replaces the message and Cancel keeps the original. You can also revise earlier answers to questions. Approvals now require a deliberate choice.

Paste screenshots directly into the composer, scroll long drafts and undo edits. History controls open reliably in debug builds. Copy selections across distant messages, follow project file links and inspect full patches. Tool summaries distinguish failed operations from completed work.

## 0.1.16 (2026-12-13)

### Fixes

#### Make Flash transcripts more compact and easier to scan

Web links have dotted underlines and a small arrow that stays out of copied text. Related tool calls share a single expandable summary, with integration names, command counts and visible failures.

## 0.1.15 (2026-12-13)

### Fixes

#### Simplify model selection in Roder Flash

Scan model names and logos in a compact list. Search still matches provider names and model IDs. Standard effort levels use a solid blue slider with stops, and Ultra has a flowing gradient with drifting sparks.

## 0.1.14 (2026-12-13)

### Features

#### Update Roder Flash automatically on macOS

Flash now checks for signed, notarized releases in the background. Keep working until the next launch, or restart from the app menu when convenient. Use the same menu to check manually or turn automatic updates off. Release bundles include the SSH servers for Apple silicon, Intel Macs and both Linux architectures.

## 0.1.13 (2026-12-13)

### Fixes

#### Slim down the Flash composer

Give the transcript more space, add native icon buttons with tooltips, and start or stop dictation from the composer. Keep the model and permission labels visible alongside the controls.

## 0.1.12 (2026-12-13)

### Fixes

#### Refine the Flash composer and conversation view

Choose reasoning effort with a slider, switch models by family and review permission modes before applying one. Flash also clarifies workspace navigation, keeps your place when loading history, groups image previews and presents tool results with expandable details.

## 0.1.11 (2026-12-11)

### Fixes

#### Make it easier to open another workspace in Flash

Use the Open Folder button in the title bar or the File menu to choose a
folder and open it in a separate window. The native shortcut works from
focused controls, and Flash reports errors opening the folder picker or
launching the new workspace window.

## 0.1.10 (2026-12-10)

### Fixes

- Quit Roder Flash with Cmd+Q, and add a Quit item to its macOS application menu.

## 0.1.9 (2026-12-10)

### Fixes

- Integrate Flash tabs into the macOS title bar beside the native window controls, with rounded tabs and theme-matched chrome instead of a separate white header.
- Remove the token count beneath the Flash message composer.

## 0.1.8 (2026-12-10)

### Fixes

- Keep Flash tool groups open or closed as successive calls run and finish, instead of repeatedly collapsing and reopening the transcript.

## 0.1.7 (2026-12-10)

### Fixes

- Give Roder Flash its own brand-orange lightning bolt on a warm beige tile in Finder and the Dock.
- Open the Flash model picker while models load, switch models without redundant catalog lookups, and add 120 ms transitions to the model, command, and tab pickers.

#### Install and update Flash remote servers over SSH

Flash supplies a verified app-server on first connection and stages updates for managed remote workspaces. Active clients, turns and queued work can finish before the daemon switches builds.

#### Switch between local and SSH threads in Roder Flash

Flash has numbered horizontal tabs, keyboard navigation, and a Command-K picker for open tabs, recent remote workspaces, and SSH host aliases. Remote tabs attach to persistent Roder daemons using OpenSSH and restore their conversations when reopened.

## 0.1.6 (2026-12-10)

### Fixes

#### Send large image batches in Flash

Flash and its persistent daemon now split large messages into WebSocket frames so image batches can be sent and reopened within the existing message size limit.

## 0.1.5 (2026-12-10)

### Fixes

#### Work with files, models and follow-ups in Roder Flash

Flash has a workspace sidebar, a centered conversation and a compact composer. Pick files, search available models and reasoning levels, queue a follow-up with Return, or steer the active turn. File snapshots survive client restarts.

## 0.1.4 (2026-12-10)

### Fixes

#### Simplify tool calls in Roder Flash

Group consecutive tool calls into a compact activity summary. Expand a call inline to see its command, arguments and output. Running and failed calls show their status in the transcript.

## 0.1.3 (2026-12-10)

### Fixes

#### Resume long conversations with inline images in Flash

Render visible transcript rows on demand, restore embedded images when paging or reopening a thread, and keep image attachments with saved drafts. Drag images into Flash, click an image to enlarge it, or drag it to another application.

## 0.1.2 (2026-12-10)

### Fixes

#### Name the native GPUI workspace Roder Flash

Open Roder Flash with `roder flash`. The macOS release includes Roder Flash.app.

## 0.1.1 (2026-12-10)

### Features

- Add a native GPUI workspace with tabbed conversations and a persistent local app-server. Reattaching clients can recover outstanding questions and tool approvals.
