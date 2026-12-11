# Roder Flash

A native GPUI workspace for [Roder](https://roder.sh). Install Roder Flash.app in Applications and run `roder flash` from your project. From a source checkout,
run `cargo run -p roder-gpui`. Use **＋** in the tab strip to start another thread and
**Threads** to open saved conversations. **Commands** opens the command palette.

The first tab starts a local app-server daemon for the workspace and selected
backend. Each tab attaches over an authenticated loopback connection. Closing
the window detaches the client. Reopen in the same directory with the same
configuration to restore tabs and reconnect to running turns.

Click **Open Folder** in the title bar or choose **File > Open Folder** (**⌘O**
on macOS) to open another workspace in a separate window. Press **⌘T** or use
the title bar **＋** for a new thread in the current workspace. **⌘W** closes
the active tab. The packaged app remembers the last workspace when opened
from Finder. Use **Queue** to run a follow-up after the current turn or
**Steer now** to send it into the current turn.

**⌘K** opens the tab and SSH picker. Search for a tab, choose an SSH config
alias, or enter `ssh://user@host:port/absolute/workspace`. Use the arrow keys
and Return to select. The remote login needs a trusted host key, key or agent
authentication, a writable home directory, gzip and either sha256sum or shasum.
Flash uploads the bundled server for the host's architecture over SSH, verifies
its SHA-256 and reuses the copy in `~/.local/share/roder/flash-server`.
The bundled Linux builds require glibc 2.35 or newer and system CA certificates.
The host can start without Roder installed. Opening a connection from an
updated Flash stages its matching build. A managed workspace daemon switches
builds once clients detach and active turns and queued work finish.
An independently started daemon keeps serving until its normal restart. **Threads** opens saved conversations on the active host.
**⌘T** inherits the active host. Choose **New local tab** in the picker to
return to a local workspace. Successful destinations remain in the picker.

**⌘1–8** selects a numbered tab, **⌘9** selects the last tab, and **Ctrl-Tab**
and **Ctrl-Shift-Tab** cycle in either direction. **⌘[** and **⌘]** also cycle.
The Rex-style **Ctrl-A** prefix accepts **C** (new), **N** (next), or **P**
(previous).

Pass `--record-api-transcript FILE` to record traffic from all tabs into a
single JSONL file. With `--record-ui-frames`, it also saves semantic views
alongside the transcript in `FILE.frames/`.

The native end-to-end test uses a temporary workspace and the mock model.
With a macOS desktop and `cua-driver` available, run
`python3 e2e/gpui_resume.py /path/to/roder-gpui`.
The same test accepts `--pi` to exercise the Pi process adapter with the
repository's external backend fixture, including selection, confirmation,
cancellation, multiline editing and restoring a pending request.

Use **＋** or drop files into a conversation. Images are sent as image inputs. Text documents retain their contents and filenames. Other file types travel as named base64 data in text context. The model control opens a searchable picker with the backend’s available models and reasoning levels. During a turn, **Return** queues a follow-up. Use **Edit**, **Remove**, or **Steer** on a queued item. Click a thumbnail for a
full-size window, drag it to the composer to reuse it, or drag it to Finder to
copy the original. Flash keeps dropped files under the configuration directory
in `desktop/attachments` so a saved draft can reopen after its source moves.

To stress paginated history and image restoration on macOS, run
`python3 e2e/gpui_long_history.py /path/to/roder-gpui /path/to/roder --turns 8192 --hd --tool-gallery --finder`.
The test seeds a temporary thread, uses the native UI to load older messages,
drags high-resolution PNGs to and from Finder, kills and reopens Flash, and
compares the submitted images with the originals. The Finder checks move the
pointer and activate temporary windows. Pass `--evidence DIR` to save gallery
and preview screenshots.

Validate the SSH flow on macOS with
`python3 e2e/gpui_ssh.py /path/to/roder-gpui /path/to/roder`. This test starts
a private loopback sshd with temporary keys and exercises the installed UI,
including first-use installation, a dropped connection, deferred update and
reopening the remote thread. The test expects a packaged app.

To include additional hosts in a local macOS app bundle, pass one
`--server PLATFORM=/path/to/roder` argument per cross-built CLI to
`scripts/package-gpui-macos.py`. The platform keys are `macos-aarch64`,
`macos-x86_64`, `linux-aarch64` and `linux-x86_64`. The script includes
the build machine's native CLI from beside the GPUI binary by default.
