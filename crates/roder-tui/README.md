# roder-tui

`roder-tui` is the terminal user interface for [Roder](https://roder.sh).

## What It Does

It renders the interactive Roder TUI, including transcript timelines, tools, palettes, forks, knowledge, remote nodes, composer state, and dialogs.

## Terminal workspaces

Start `roder --persistent` to keep active turns running after you close the
terminal. Press Ctrl+C and confirm Exit to detach. Run the printed reattach
command from the same project. The terminal daemon uses your terminal policy,
not Flash's Bypass setting. It exits after 30 idle minutes without clients.
Without `--persistent`, exiting still stops active work.

The terminal saves drafts, cursor positions, attachments and local queued
prompts under `tui-drafts-v1` in your Roder config directory. These files
are local, not encrypted. Recovered follow-ups wait for you: review them
before pressing Enter in an empty composer. Up edits the last queued prompt;
Alt+Up and Alt+Down rotate the queue. Only the active turn runs while detached.

- Ctrl+O or `/threads` searches saved threads across projects. Ctrl+P pins
  the selected entry for this session. Enter switches; Esc cancels.
- Ctrl+G edits the current goal separately from the draft. Ctrl+J adds a
  line, Enter saves and Esc cancels.
- `/patches` groups successful edits from the latest turn by file. The
  counts sum the tool previews, not the Git diff. Enter inspects, Esc goes
  back and `q` closes the view.
- `/workers` reads the local Flash project board. Ctrl+R refreshes it;
  Enter opens a linked worker. This does not start a coordinator.
- `/models` searches providers, models and reasoning levels. Left and Right
  preview supported effort levels. Enter applies, Esc cancels.
- `/auth [provider]` shows sign-in instructions or opens the provider prompt.
  Check earlier tool effects before using `/retry` to resend a failed prompt.

With timeline focus, use `[` and `]` for prompts, `{` and `}` for completed
replies, and Enter on a work summary to expand or collapse its tools.
End returns to the live tail.

## Rex terminal integration

Run Roder directly in a Rex pane (not inside tmux). Roder supplies a short title
for the current thread and uses the [Rex Program Status Protocol](https://www.superlogical.com/rex/docs/build/program-status)
to report working, waiting for tool approval or an answer, finished, and failed
turns. Rex can show activity in background tabs and in its session picker. Roder
does not change manually assigned tab names or configure tab artwork.

If Rex keeps showing a program name and directory instead of the thread title,
turn off **Settings > Terminal > Titles > Prefer generated titles** in Rex.
Thread titles can come from the first prompt. To keep thread text out of Rex's
title and status metadata without disabling activity, start Roder with
`RODER_REX_THREAD_TITLES=0 roder`.

## Transcript links

Ctrl-click a linked label in the assistant transcript to open its URL, or use
Cmd-click on macOS with a terminal that supports native hyperlinks or reports
the Command key. A plain click still works for selecting text.

## Transcript image previews

Local image attachments and successful `view_image`, `media_generate_image`, and
`media_attach` results can render pixel previews in the transcript. PNG, JPEG,
and WebP are decoded on a background worker, with a 32 MiB encoded-input limit,
a 64 MiB raster limit, and a maximum preview of 48 columns by 20 rows.
Image pixels never become message source or clipboard content.

Kitty and Ghostty are recognized through their terminal environment; Foot/Sixel
also requires measured terminal cell dimensions. Unknown terminals retain a
file label instead of emitting unsupported escape sequences. Set
`RODER_IMAGE_PROTOCOL=none` to disable pixels, or `kitty` / `sixel` to explicitly
select a supported protocol. Under tmux, previews default to labels: opt in only
when the outer terminal supports that protocol and tmux passthrough is enabled
(`set -g allow-passthrough on`). Sixel still requires measurable cell dimensions.

Previews reserve transcript rows, clip at both viewport edges, re-encode after
width changes, and never paint into the composer. Kitty uses virtual placements
and deletes only Roder-owned image data when a preview is replaced or evicted.
All pixel previews are suspended while a popup is open; owned Kitty placements
and visible Sixel cells are cleared before the popup is drawn, and protocols are
rebuilt when previews resume.
Remote URLs and arbitrary paths in prose are not fetched or decoded.
`view_image` arguments are resolved only for a known local thread, relative to
that thread's authoritative workspace rather than the UI process directory.
Remote and unknown-origin timelines do not reinterpret runner paths as host
files; explicit host media artifacts must carry absolute storage paths.

## How It Fits Into Roder

Roder is an agentic software development system with a Rust CLI/TUI, a JSON-RPC app-server, SDKs, package resources, and first-party runtime extensions. This package is released as part of that workspace so downstream users can depend on the same component boundaries that Roder itself uses.

## Links

- Roder website: https://roder.sh
- Repository: https://github.com/RoderAI/roder

## Publishing

This package is versioned and published with the Roder workspace. Before publishing, run:

```sh
make registry-readmes
python3 scripts/generate-knope-config.py --check
```
