---
roder-gpui: patch
roder-tui: patch
roder: patch
---

# Scroll continuously through long Flash conversations

Flash loads older messages as you scroll up and keeps your place and text selection as they arrive. Tighter spacing lets you see more messages, tool calls and threads at once. Drag the scrollbar to move through loaded history, or hover over the marks on the left to preview a turn and click to jump. The counter shows your current turn and how many are loaded.

Use **⌘⌥↑** and **⌘⌥↓** to step between turns. **⌘Home** jumps to the beginning, **Esc** cancels the jump, and **⌘End** follows the latest reply. Flash reuses unchanged messages when editing or streaming, and both Flash and the terminal insert older history in batches.
