---
roder: minor
roder-tui: minor
roder-gpui: patch
---

# Show what shell commands do

Shell rows now name the files a command reads and the patterns it searches for, even when it starts with
`cd`, prints headings or loops over files. For example, `cd app && cat a.rs; sed -n 1,40p b.rs` shows as
`Read a.rs, b.rs:1–40` instead of `Run commands cd, cat +1 more`.

Commands that change something lead with that: `Run cargo test`, `Edit a.rs`, `Write notes.md`.
