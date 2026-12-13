---
roder: patch
roder-ext-antigravity-backend: patch
---

# Show images in reloaded Antigravity sessions

agy's `session/load` replays only the text of past prompts. Reloaded Antigravity threads now restore the images agy stored for each prompt, reading only that session's own upload folder, and also accept ACP `image` replay blocks.
