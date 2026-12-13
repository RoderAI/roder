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
