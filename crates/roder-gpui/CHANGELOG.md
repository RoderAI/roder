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
