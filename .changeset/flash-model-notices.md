---
roder-gpui: patch
roder-tui: patch
roder: patch
---

# Keep model changes out of the Flash conversation

Changing the model or reasoning effort updates the composer without adding a System message to the thread. Flash still shows errors when a change fails.
