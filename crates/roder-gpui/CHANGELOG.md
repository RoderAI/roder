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
