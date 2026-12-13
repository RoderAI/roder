---
roder-gpui: patch
roder-tui: patch
roder: patch
---

# Resume queued Flash messages after a restart

Flash restores each thread’s queued messages, attachments and ordering when you reopen it. The daemon also recovers pending work after a restart. If delivery was interrupted before it could be confirmed, the message stays visible for review so it isn’t automatically sent twice.
