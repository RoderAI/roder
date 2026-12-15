---
roder-gpui: patch
roder-tui: patch
---

# Keep the Flash scrollbar sized for the whole thread after restart

Flash remembers transcript height at the current pane width and uses stored
message counts to estimate unloaded history. Scrollbar jumps can reach earlier
pages without moving the viewport to each intermediate page.
