---
roder: patch
roder-tui: patch
---

# Scroll smoothly in the terminal

The mouse wheel and trackpad now glide through the transcript, side chat, agent view and tool details instead of jumping about ten rows at a time. A burst of trackpad events redraws at most 60 times a second, and frames no longer tear in terminals that support synchronized updates. Clicking or pressing a key stops the glide. Set `smooth_scroll = false` under `[tui]` to jump as before; `scroll_speed` still sets the distance.
