---
roder-tui: minor
roder: patch
---

# Built-in backend menu, working keymap overrides, and RODER_THEME

The Ctrl+P **Agent backend** menu now lists only backends compiled into the running binary, so the released build no longer offers Antigravity and then fails to start it. `TuiApp::with_available_agent_backends` sets the list.

`[tui.keymap]` overrides now drive live key handling for `palette/open` (default Ctrl+K, previously misreported as Ctrl+P) and `mode/cycle` (Shift+Tab). Unknown action ids, actions that cannot be rebound yet, and unparseable keys are reported as startup warnings instead of being dropped silently.

Themes can be pinned with `RODER_THEME` (the misspelled `ROADER_THEME` still works) or with `[tui.theme] active` in `~/.roder/config.toml`, which was documented but never read.

Docs now distinguish the Ctrl+K command palette from the Ctrl+P menu and list only the `[speed_policy]` keys that exist.
