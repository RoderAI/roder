# Roder Flash

A native GPUI workspace for [Roder](https://roder.sh). Install Roder Flash.app in Applications and run `roder flash` from your project. From a source checkout,
run `cargo run -p roder-gpui`. Use **New tab** to start another thread and
**Threads** to open saved conversations. **Commands** opens the command palette.

The first tab starts a local app-server daemon for the workspace and selected
backend. Each tab attaches over an authenticated loopback connection. Closing
the window detaches the client. Reopen in the same directory with the same
configuration to restore tabs and reconnect to running turns.

Press **⌘T** for a new tab, **⌘W** to close the active tab and **⌘O** to
choose a workspace on macOS. The packaged app remembers the last workspace
when opened from Finder. Use **Queue** to run a follow-up after the current
turn or **Steer now** to send it into the current turn.

Pass `--record-api-transcript FILE` to record traffic from all tabs into a
single JSONL file. With `--record-ui-frames`, it also saves semantic views
alongside the transcript in `FILE.frames/`.

The native end-to-end test uses a temporary workspace and the mock model.
With a macOS desktop and `cua-driver` available, run
`python3 e2e/gpui_resume.py /path/to/roder-gpui`.
The same test accepts `--pi` to exercise the Pi process adapter with the
repository's external backend fixture, including selection, confirmation,
cancellation, multiline editing and restoring a pending request.
