---
roder: patch
roder-tui: patch
---

# Bring back queued prompts reliably

If another Roder still had a thread open for a moment, or a program was starting at the wrong time, a
restarted Roder could hide that thread's queued prompts and unfinished draft, and stop saving new ones
for the whole session. It now keeps trying, and brings them back once the thread is free.

If a thread stays open in another Roder, or its saved drafts can't be read, the conversation says so.
Recovered prompts still wait for you to press Enter.
