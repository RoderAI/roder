---
roder: minor
roder-tui: minor
roder-app-server: minor
roder-core: minor
roder-protocol: minor
roder-sdk-typescript: minor
roder-sdk-python: minor
---

# Ask a side question while Roder works

`/side` opens a side chat about the current conversation, even while a turn is running. `/btw` does
the same. The side chat can read and search files but not change them. The main thread never sees
it, and Esc closes and deletes it.
