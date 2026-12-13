# Roder Flash

A native GPUI workspace for [Roder](https://roder.sh). Install Roder Flash.app in Applications and run `roder flash` from your project. From a source checkout,
run `cargo run -p roder-gpui`. Use **＋** in the tab strip to start another thread and
the **Threads** history icon to open saved conversations. The **⌘** button
opens the command palette. Hover over any toolbar icon to see its action.

The first tab starts a local app-server daemon for the workspace and selected
backend. Each tab attaches over an authenticated loopback connection. Closing
the window detaches the client. Reopen in the same directory with the same
configuration to restore tabs and reconnect to running turns.

## Updates on macOS

Install **Roder Flash.app** in `/Applications` or `~/Applications`. On Apple
silicon, **Roder Flash > Automatic Updates** is on by default. Flash checks
GitHub after launch and about every six hours while open. Multiple workspaces
share the preference and download one copy. Use **Check for Updates…** for
an immediate check, including when automatic updates are off.

Flash checks the archive size and SHA-256, then verifies the app's version,
Developer ID, bundle identity and notarization before swapping it into place.
If installation fails, check that your account can write to the Applications
folder. A failed check leaves the running workspace open. Updates take effect
on the next launch. **Restart to Use Flash…** reopens just the current workspace
and leaves the daemon running. Restarting ends any API transcript recording
so the existing file is preserved.

Automatic and manual updates are available for the Apple silicon app.
Source builds outside the Applications folders, Intel clients and background
app servers do not run the updater. To verify update checks with a temporary
copy of a current build, run `python3 e2e/gpui_updates.py "bin/Roder Flash.app"`.
This test needs cua-driver and access to the public GitHub API.

## Working with tabs

Click **Open Folder** in the title bar or choose **File > Open Folder** (**⌘O**
on macOS) to open another workspace in a separate window. Press **⌘T** or use
the title bar **＋** for a new thread in the current workspace. **⌘W** closes
the active tab. Closing the last tab keeps that thread and its draft available
on the next launch. The packaged app remembers the last workspace when opened
from Finder. Use **Queue** to run a follow-up after the current turn or
**Steer now** to send it into the current turn.

**⌘K** opens the tab and SSH picker. Search for a tab, choose **Connect via SSH**, pick an SSH config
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

Click the model in the composer to adjust reasoning effort. Drag the slider
and release to apply, or preview with the arrow keys and press **Return**.
**Esc** cancels a preview. Click the model name inside the popup or press
**Tab**, then **Return**, to search the provider catalog. Search by model name,
ID or provider. Hover over a model for its full ID. The slider appears
when a model has multiple reasoning levels. Dots mark the available levels
on the solid blue slider. Ultra uses an animated gradient that respects
Reduce Motion on macOS. Click the permission mode beside the attachment
button to review the available modes and select one.

Click the microphone to dictate into the current draft. Click its red stop
button to transcribe, or press **Esc** to cancel. Switching tabs cancels
dictation. Flash uses the configured Roder recorder and speech provider.
An explicit microphone click works even when the Space shortcut is off.
During a turn, the split arrow steers, the list with a plus queues a follow-up,
and the square stops the turn.

**Load earlier messages** keeps the current message in view. Use **Jump to
latest** to follow new output again. Web links have a dotted underline and ↗.
Hover to see the destination or drag to select text. Tool activity stays
on one line until you expand it. Hover for the full summary or click to
inspect individual calls, diffs and raw input or output.
**F6** moves focus between the composer and the image
gallery. Use **Tab** to move between images and **Return** to open one.

Use **＋** or drop files into a conversation. Images are sent as image inputs. Text documents retain their contents and filenames. Other file types travel as named base64 data in text context. During a turn, **Return** queues a follow-up. Use **Edit**, **Remove**, or **Steer** on a queued item. Click a thumbnail for a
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
