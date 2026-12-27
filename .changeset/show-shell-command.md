---
roder: minor
roder-tui: minor
---

# Show the command in Run rows

**Run** rows in the timeline now show the command that ran, cut to the width of the terminal. They used
to show a short name such as `gh pr view`, or just `shell command` for scripts Roder could not name.
Expand a row to see the whole script. Rows that only read, search, write or edit files keep their short
names.
