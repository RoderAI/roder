# Roder end-to-end TUI tests

Black-box tests that spawn the real `roder` binary under a pseudo-terminal
and drive it like a human would — typing, clicking, pasting, resizing.
Powered by [`tuiwright`](https://github.com/pandelisz/tuiwright) (installed from PyPI via `uv sync`).

## Setup

Build Roder:

```bash
make build
```

Install Python deps via `uv` (one-time, ~3 s):

```bash
cd e2e
uv sync --group dev
```

## Run

```bash
cd e2e
uv run pytest                                # all tests, in parallel
uv run pytest -n0 -s                         # one at a time, output as it happens
uv run pytest tests/test_startup.py -v       # one file
uv run pytest -k "settings" -v               # one keyword
uv run pytest --snapshot-update              # refresh snapshots after a UI change
```

The test runner picks up `bin/roder` automatically. Override with:

```bash
RODER_BIN=/path/to/other/roder uv run pytest
```

To run against a local tuiwright checkout, for example an unreleased version:

```bash
uv run --no-project --with-editable ~/w/tuiwright \
  --with pytest-asyncio --with pytest-timeout pytest
```

## In CI

`.github/workflows/tui-e2e.yml` makes a debug build of the CLI and runs this
suite on pull requests and pushes to `master` that change Rust code, themes or
these tests. It does not run when only dependencies change; start it by hand for
those:

```bash
gh workflow run tui-e2e.yml --ref your-branch
```

When a test fails, download `tui-e2e-reports` from the run. The `.html` file
steps through the test with the screen after each step, and the `.md` file is
the same for a coding agent.

If you change the UI on purpose, run `uv run pytest --snapshot-update` against
your build and commit the changed `.screen` files with it.

## What's covered

| File | Scope |
|---|---|
| `test_startup.py` | Binary launches, status line, welcome message, terminal modes |
| `test_status_bar.py` | Top and bottom status rows, shortcut hints |
| `test_claude_code_output.py` | Warnings from the `claude` CLI stay off the screen, and a crash shows its reason |
| `test_composer.py` | Typing, backspace, multi-line paste, unicode input |
| `test_composer_editing.py` | shift+enter, ctrl+j, word delete, wide characters, large paste, drafts |
| `test_conversation.py` | Prompt and reply, shell commands, `/clear`, window title, bell, drag to copy |
| `test_model_clicks.py` | Clicking the model and its reasoning effort in the top row and composer, and which choices become the default |
| `test_modes.py` | Permission mode cycling, shell mode |
| `test_settings_modal.py` | ctrl+p menu rows and keyboard selection |
| `test_overlays.py` | Menus, dialogs, thread switcher and slash palette, by keyboard and mouse |
| `test_queue_recovery.py` | Queued prompts move to another window when the first one dies |
| `test_shell_rows.py` | A long script is named in its row |
| `test_web_search.py` | A search provider without a key is reported at startup and in the menu |
| `test_side_chat.py` | `/side` and `/btw`: replies, isolation from the main thread, deletion on close |
| `test_open_in_rex.py` | Links use `rex open` in a Rex terminal, and its errors are shown |
| `test_timeline_focus.py` | Moving focus between composer and timeline |
| `test_mouse_interactions.py` | Clicks and scroll bursts |
| `test_exit_dialog.py` | Exit confirmation |
| `test_exit_and_resume.py` | Exit code, terminal restored on exit, `roder resume` |
| `test_resize.py` | Shrink to 80×24, grow back, tiny terminals, rapid SIGWINCH burst |
| `test_visual_regression.py` | Cell-grid snapshots of stable layouts |

New tests should use the `roder` fixture from `conftest.py`: it starts Roder
in an empty project with no host environment and waits until it is ready.

Tests run side by side, so a test must not share anything with the others: no
fixed ports, no files outside `tmp_path`, and no system clipboard.

## Tips

- Failing tests dump the full annotated screen to the report — read it
  first, then look at `pytest --tb=long` for the call site.
- The asciinema cast file for any failing test is retained under
  `pytest`'s `tmp_path`. Print the path with `pytest --tui-trace-dir=.`.
- For a flaky test, run it 20 times: `uv run pytest tests/test_x.py --count=20`
  (requires `pytest-repeat`).
