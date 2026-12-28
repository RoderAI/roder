# Roder TUI Keymap

The TUI keeps keyboard actions aligned with mouse interactions so clickable regions remain reachable without a mouse.

## Defaults

| Action | Default keys |
| --- | --- |
| Open command palette | `ctrl+k` |
| Switch between threads without clearing the draft | `ctrl+o` or `/threads` |
| Pin a thread for this session | `ctrl+p` in the thread switcher |
| Edit the thread goal | `ctrl+g`, `enter` saves, `esc` cancels |
| Search models and preview reasoning effort | `/models`, then `left` or `right` |
| Inspect this turn's file edits | `/patches`, then `enter` on a file |
| Inspect the local project board | `/workers`, `ctrl+r` refreshes |
| Jump between prompts or completed replies | `[` / `]` or `{` / `}` with timeline focus |
| Open model, provider, backend, and settings menu | `ctrl+p` |
| Cycle policy mode (`default` -> `accept_all` -> `bypass`) | `shift+tab` |
| Focus next region | `tab` |
| Focus previous region | `shift+tab` |
| Queue a prompt while a turn is running | `tab` (composer has content) |
| Reorder queued prompts | `alt+up` or `alt+down` picks one; then `up`/`down` choose, `alt+up`/`alt+down` move, `enter` finishes. Or click a row's `↑` or `↓`, or drag it. |
| Resume a recovered queue | `enter` with an empty composer |
| Steer the running turn | `enter` (while a turn is active) |
| Expand or collapse a tool call | `enter` |
| Open a focused URL or file reference | `enter`, `o` |
| Fold or unfold a long message | `enter` |
| Copy active selection | `c` |
| Paste transcript selection to composer | `p` |
| Approve / reject focused diff hunk | `a`, `r` |
| Scroll focused surface | mouse wheel |
| Fast scroll focused surface | `ctrl` + mouse wheel |

## Configuration

Global shortcuts can be overridden in `~/.roder/config.toml` under `[tui.keymap]`.
Each entry maps an action id to one key or a list of keys:

```toml
[tui.keymap]
"palette/open" = ["ctrl+o", "f1"]
"mode/cycle" = "alt+m"
```

Rebindable actions:

| Action id | Default |
| --- | --- |
| `palette/open` | `ctrl+k` |
| `mode/cycle` | `shift+tab` |

Keys are written as optional `ctrl+`, `shift+`, or `alt+` modifiers followed by
a character or a named key: `enter`, `esc`, `tab`, `space`, `backspace`,
`delete`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`,
or `f1`..`f24`. An override replaces that action's default keys.

Other action ids in `roder_tui::keymap::Action` are context-specific and keep
their built-in keys. Unknown action ids, actions that cannot be rebound yet, and
keys that do not parse are ignored, and the TUI shows a warning for each one
when it starts.

## Scrolling

The wheel and trackpad glide to the new position. Terminals draw whole rows, so
the glide moves in one-row steps at its finest. Settings go under `[tui]`:

```toml
[tui]
smooth_scroll = true   # false jumps straight to the new position
scroll_speed = 10      # rows per wheel event; lower suits trackpads

[tui.scroll_acceleration]
enabled = true         # repeated events travel up to 2.4 times further
```

Command execution shell can be configured under `[tools]`; it is also exposed
from the Ctrl+P settings menu.

```toml
[tools]
shell = "zsh"
```
