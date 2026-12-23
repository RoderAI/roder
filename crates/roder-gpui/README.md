# Roder Flash

A native GPUI workspace for [Roder](https://roder.sh). Install Roder Flash.app in Applications and run `roder flash` from your project. From a source checkout,
run `cargo run -p roder-gpui`. The **⌘** button opens the command palette.
Hover over a toolbar icon to see its action.
Press **Cmd+,** (**Ctrl+,** on Windows/Linux) in a chat to search Roder settings.

Flash always uses **Bypass**, including when reopening a thread or connecting
over SSH. Tools can edit files and run commands without Roder approval prompts.
For approval prompts, use the terminal client with `roder --mode default`.

On first launch, choose **Codex**, **Claude Code**, or **Other providers**.
If Flash can't find Claude Code, install the CLI, run `claude` to sign in,
then select **Check again**. **Skip for now** keeps your normal startup
settings. To start another session or revisit permissions, press ⌘K or
Ctrl+K and search for **Set up Roder Flash**.

On macOS, Accessibility and Screen Recording are optional. Select **Allow**
for each permission you want, then approve the host macOS names in System
Settings. Return to Flash to refresh the status. To do this later, choose
**⌘K → Set up computer use**, or click **Set up computer use** on a failed
desktop action. The dialog checks this project's server as well as Flash and
restarts the server if it started before access was granted. Granting access doesn't
enable [computer use](#built-in-computer-use-on-macos) in your Roder config.

Open **Accounts & providers** with ⌘K or Ctrl+K and search for “Codex”.
Flash checks `codex login status` using Codex Desktop's bundled executable
on Windows and macOS, then tries the local CLI. On Windows the Store app
works even when `codex` isn't on PATH. New local threads with no configured
model, backend, provider or separate Roder Codex login prefer a signed-in
Desktop installation. **Use local Codex** opens a thread with that sign-in.
Codex manages the account. Flash doesn't copy credentials or take over an
actively running conversation.
For Roder's own tools, choose **Use Roder** if needed, then **Sign in to Codex**
in Accounts to connect separately through your browser. SSH projects use
the remote machine's configuration.

On macOS, `make flash` prints the path to the local app. If a window is
using `bin/Roder Flash.app`, the builder leaves that copy in place and uses
the first available preview directory under `bin/`. This keeps the system
file picker working in the open window.

Flash starts a persistent app-server daemon for each local project and backend.
Each conversation attaches over an authenticated loopback connection. Closing
the window detaches the client. Reopen from the same directory to restore the
project order, selected threads, drafts and sidebar visibility. When opened
from Finder, the packaged app uses the last launch directory.

## Run something on a schedule

Ask in a thread: "do this every 2 hours" or "check CI every weekday at 9". Roder
saves the schedule with that thread and moves it to **Automations** in the sidebar,
marked with a clock. Hover over it to see the schedule. Each run continues the same
conversation, waiting if the thread is busy. Ask in the thread to change it, or
right-click it for **Pause automation** and **Remove automation**.

Runs continue with the window closed. After a restart of your computer, open the
project in Flash to continue them. This works in Roder threads, not in threads on
the Codex, Claude Code, Pi or Antigravity backends.

## Connect Chrome

In a local chat, click **Set up Chrome** on a disconnected browser card or
choose **Cmd+K → Set up Chrome**. Flash checks this project's connection.
If the extension is already installed, choose **Already installed? Pair**.
Otherwise:

1. Click **Set up Chrome** to download and verify the official extension.
2. In Chrome 116 or newer, open `chrome://extensions`, enable **Developer mode**,
   click **Load unpacked** and select the folder Flash revealed. Keep it in place.
3. Click **Pair Chrome** in Flash. The extension reads the local pairing page;
   no token needs to be pasted. Wait for the connected status before retrying.

Only pair a trusted profile. The extension can access signed-in tabs and the
project server. On Windows and Linux, use Chrome as the default browser for pairing.

## Connect Roder Mobile

Open a local chat, press **Cmd+K** (**Ctrl+K** on Windows/Linux) and choose
**Quick Connect Mobile**. Join the same Tailscale network or trusted Wi-Fi
on both devices, then start sharing on the matching address. Prefer Tailscale:
the local `ws://` connection is not encrypted.

In Roder Mobile, tap **Scan QR Code**, scan the code and verify the displayed
address before connecting. Alternatively, copy the private pairing link and
paste it into the app. The code grants access to the project server; do not
share it or include it in screenshots.

Closing the dialog does not stop sharing. Reopen it to refresh the connection
count or **Stop sharing** to disconnect clients and revoke the link. After a
daemon restart or network change, start sharing again and scan a fresh code.

## Built-in computer use on macOS

Choose **Use Roder** for a local workspace. To opt into native desktop
inspection and input, add this to your shared `~/.roder/config.toml`:

```toml
[cua]
enabled = true
backend = "local-macos"
```

Use a fresh project daemon after configuration changes. Reopening a window
can reconnect to the old daemon. If **⌘K → Set up computer use** is open while
you change the config, it offers **Restart project server**. Grant Accessibility and Screen Recording
to the host identified by macOS, not a standalone driver. Ask the agent to
list windows with `cua_list_windows` and inspect just the intended window
with `cua_get_window_state`. See the
[macOS qualification guide](../../examples/cua-macos/README.md).

Run `python3 e2e/gpui_cua.py /path/to/roder-flash` to test a fresh daemon
with a scripted loopback model. The external `cua-driver` submits the prompt;
Flash's embedded tools find, inspect and edit a disposable AppKit window.

## Windows x64

Download [Roder Flash Setup](https://dl.roder.sh/install/windows.exe), run it
and open **Roder Flash** from Start. Setup installs for your Windows account
without administrator access. Run a newer installer to upgrade. Remove it
from **Settings → Apps → Installed apps**. Project files and preferences stay
in place. Setup is currently unsigned.

For a portable installation:

Extract `Roder-Flash-x86_64-pc-windows-msvc.zip` to a writable folder.
Keep `bin` and `Resources` together. Open `bin\roder-flash.exe` in Explorer
to choose a project or reopen the previous workspace. To open a specific
project from PowerShell, run `.\bin\roder-flash.exe "C:\My Projects\demo"`.
The local server runs from the same executable. The release ZIP also
includes the Linux and macOS servers for SSH projects.

For a source build, use x64 Rust via rustup, Visual Studio 2022 Build Tools
with Desktop development with C++, the Windows SDK including `fxc.exe`,
CMake, and Python 3.11 or later. From the repository root in PowerShell:

```powershell
cargo build --locked --release -p roder-gpui --bin roder-flash
python scripts/package-gpui.py target/release/roder-flash.exe Roder-Flash-local.zip --windows
python scripts/test_flash_windows.py Roder-Flash-local.zip
```

This local ZIP supports local projects. The release workflow passes the
four matching server binaries via `--server`. The smoke test needs a
Windows desktop with Direct3D 11. It opens an isolated mock workspace,
waits for its local server, and closes the window.
To verify reuse on a machine already signed in to Codex Desktop, append
`--codex-desktop` to the test command. This opens a new Codex thread with
only System32 on PATH and sends no prompt.

To build Setup locally, install Inno Setup 6.7.3 and use PowerShell 7.3+
to run `./scripts/windows/build-installer.ps1 -Archive Roder-Flash-local.zip`.
The installer and SHA-256 file are written beside the archive.

## Linux

Use an X11 or Wayland desktop with Vulkan drivers. For a release archive,
extract the matching `Roder-Flash-<target>.tar.gz` and keep `bin` and
`Resources` together. Add the extracted `Roder-Flash/bin` to PATH and run
`roder-flash` from a project or `roder-flash ~/code/project` from anywhere.
Run `roder-flash --help` to see options. With the CLI installed, `roder flash` also works.

For a source build on Ubuntu 24.04, install the repository Rust toolchain,
`clang cmake lld pkg-config libxkbcommon-x11-dev libwayland-dev libxcb1-dev libfontconfig-dev`.
Run `make flash` from the repository root to build both executables. From
your project, run `/path/to/roder/target/debug/roder flash`. Keep
`roder-flash` next to `roder` or put both on PATH.

Flash uses the desktop’s window frame when available. On desktops that
leave the frame to the app, the tab bar shows the configured window buttons.
Drag empty space in the bar to move the window, double-click to maximize or
restore, and drag an edge or corner to resize.

Use **Ctrl** for **⌘**, **Alt** for **⌥** and **Shift** for **⇧** in the
shortcuts below. **Ctrl+K** opens the workspace switcher and **Ctrl+Shift+K**
opens thread commands. **Ctrl+A** selects the composer text. Use
**Ctrl+Shift+A** for the two-key prefix.

To run the Linux desktop regression, install `xvfb xauth xdotool xclip x11-utils weston openbox
imagemagick dbus-x11 mesa-vulkan-drivers` and run the following from the repo.
It uses a temporary workspace and mock model, and saves PNGs in the output directory.

```sh
xvfb-run -a -s '-screen 0 1440x960x24' dbus-run-session -- sh -c '
  openbox &
  python3 e2e/gpui_linux.py target/debug/roder-flash /tmp/flash-screenshots --wayland --cli target/debug/roder'
```

## Updates on macOS

Install **Roder Flash.app** in `/Applications` or `~/Applications`. On Apple
silicon, **Roder Flash > Automatic Updates** is on by default. Flash checks
GitHub after launch and about every six hours while open. Multiple workspaces
share the preference and download one copy. Press **⌘K**, type `update` and
choose **Check for Updates…** to check immediately, even when automatic
updates are off. A progress bar shows the check, download percentage,
verification and installation. If a newer release has no Mac archive yet,
Flash says so and you can check again later.

Flash checks the archive size and SHA-256, then verifies the app's version,
Developer ID, bundle identity and notarization before swapping it into place.
If installation fails, check that your account can write to the Applications
folder. A failed check leaves the running workspace open.

After installation Flash reloads the workspace automatically. The old window
stays open until the updated window opens in its place. Tabs, split panes and
drafts come back from the saved session. Active turns and queued messages
stay with the same background daemon, including when you quit with **⌘Q**.

Flash waits while you type, edit a queued message or have an integrated
terminal open. API transcript recordings keep the current client running
until you quit. If the updated window fails to open, retry with **Reload Flash**
in the app menu.

Automatic and manual updates are available for the Apple silicon app.
Source builds outside the Applications folders, Intel clients and background
app servers do not run the updater. To verify update checks with a temporary
copy of a current build, run `python3 e2e/gpui_updates.py "bin/Roder Flash.app"`.
This test needs cua-driver and access to the public GitHub API.

## Integrated terminal

Click **>_** in the title bar, press **Ctrl+`**, or choose **New Terminal**
from **⌘K**. The terminal opens in a split below the chat, or to the right if
a terminal is focused. Use **Ctrl+Shift+`** to always open it to the right.
Terminals are ordinary workspace tabs. Select one in the sidebar, split it
with **⌘D** or **⇧⌘D**, drag its pane grip, or zoom it with **⇧⌘Return**.
Switching away keeps the shell running. Closing the tab, project or window
ends the session. Flash does not restart processes on relaunch.

Local sessions start in the project folder. OpenSSH projects use a separate
interactive SSH session with the project's host and path. Boat and ComputeSDK
projects do not support the integrated terminal.

The terminal uses Alacritty's Rust engine and a PTY. Scroll through up to
20,000 history lines with the wheel or **Shift+Page Up/Down**. Drag to select,
double-click a word or triple-click a line. Hold **Shift** to select when a
terminal program captures the mouse. Use **⌘C/V** to copy/paste, **⌘F** to
find text and **⌘+/−/0** to adjust or reset text size. On Linux and Windows,
use **Ctrl+Shift** instead of **⌘** for those terminal actions.

**Ctrl+C**, **Ctrl+D** and **Ctrl+P** go to the foreground program. Use
**Ctrl+Shift+P** to switch between open tabs while the terminal has focus.

## Projects and threads

Press **⌘R** (**Ctrl+Shift+R** on Linux and Windows) to rename the focused
thread or terminal. Type over the selected name and press **Return** to save
or **Esc** to cancel. Terminal names last for the session and take precedence
over titles sent by the shell.

**⌘K** opens a search palette over the current workspace. Your conversation,
sidebar and draft stay in place. Click outside to dismiss the palette or use
**Escape** to go back one level at a time.

Open one or more folders with **⌘O** or drag them from Finder onto the tab bar.
You can also paste a folder path such as `~/work/project` into **⌘K** and press
**Return**. Press **⌘T** to start a thread in the current project.
The new thread shows the project name, folder and available Git branch.
Select one of the five most recent threads to resume it, or choose **View all**
to search the project's history. The sidebar can stay closed.

If the system dialog is unavailable, Flash opens its own picker for folders
and attachments. Click a folder to browse it, press **⌘↑** to go up, or use
**⌘V** to paste a path. **⌘-click** selects multiple items. **Esc** cancels.

Each folder gets a project tab in the same window.
Hover over a project tab to see its open threads and click a thread to jump
directly to it. Requests and running threads appear first.
Local projects have a folder icon and SSH projects have a terminal
icon. Hold **⌘** to see the number shortcuts. Drag tabs to reorder them or
right-click any tab to bookmark, move or close it without switching to it.

To work on two threads side by side, choose **Split Right** (**⌘D**).
Choose **Split Down** (**⇧⌘D**) to stack them. Splitting a chat opens a new thread
in the same project. Both actions are also in **⌘K**. Pick a thread from the sidebar to show it in the
focused pane. If it is already visible, Flash focuses its pane.

Drag a thread or terminal from the sidebar onto a pane to split it. The
highlighted half shows where it will open: left, right, above or below. A
thread that already has a pane moves there. **Esc** cancels the drag.

Right-click a sidebar thread or click **…** and choose **Split Right** or
**Split Down** to open it beside the focused thread. If the chosen thread
already has a pane, Flash opens a new thread next to that pane instead.

Click a pane or use **⌃⌘** and an arrow key to focus it. Drag the divider
to resize adjacent panes. Drag the grip beside a pane title onto another
pane to swap their positions without moving the dividers. Only the focused
pane shows its composer. Split again to combine rows and columns, or
press **⇧⌘Return** to expand one pane and press it again to restore the layout.
The sidebar groups split threads under **Open panes** in layout order, including
bookmarked threads. Select a row to focus that pane.
Each pane has its own draft and scroll position. Flash saves the layout
for each project across restarts.

Right-click a project tab or a thread in the sidebar or recent list to give
it one of seven color labels. Project colors appear on tab icons, and
threads have independent colored dots. Pick the checked color again or
click **×** to clear it. Labels stay on this Mac across restarts and reordering.
With a tab or thread focused, press **Shift+F10** to open its menu, use
**←** and **→** to choose a color, then press **Return** to apply or **Esc** to cancel.

Flash checks local Git checkouts while the sidebar or recent list is visible.
The blue branch means **linked worktree**. The purple merge arrow means
**commits not in the default branch** (using the local default branch or
its cached origin ref, without fetching). The orange file means **unstaged
or untracked files**. Hover for the branch and path. Threads sharing a
checkout share its status; these badges don't attribute edits to an agent.
Use **… → Work labels** for extra manual reminders, including SSH threads.
Clearing manual labels does not hide detected changes.

New projects start with the thread list closed. Use **⌘B** or the sidebar
button to toggle it. Flash remembers the choice for each project tab when
you switch tabs, reorder them or restart the app. Hover over the small
sidebar arrow below the tabs to slide the thread list into view. The toolbar
button and left edge also work. Pick a thread to switch and dismiss the list,
or click **Dock threads** to keep it open.
Moving the pointer away or pressing **Escape** dismisses the floating list.
In narrow windows the thread list opens over the conversation. Use the
arrow keys and **Return** to select a thread. Dismissing the list leaves
your wide-window docking preference intact.

New Roder threads show the opening message until a short task title is
ready. Flash makes one background request with a bounded excerpt of that
message, without tools, attachments or conversation history. It uses the
selected model (or GPT-5.6 Luna when available through Codex). If naming
fails, the opening text remains. Manual names take precedence.

Hover over any open or recent thread and click its bookmark to keep it at
the top. Drag a row to reorder it. Dragging onto a bookmarked thread adds it
to **Bookmarked** and dragging back out removes the bookmark. Flash saves
the order and bookmarks separately for each project in this workspace.
Use **Browse threads** to search the project history.
**⌘K** also finds recent and bookmarked threads in open projects. Search
for **Reopen draft** to recover a closed thread with unsent text or files.

### Project manager

Click **.roder/project** above the thread list in a local project using the
Roder backend. First open creates a persistent coordinator conversation and
the folder's data files. Subsequent opens resume the conversation. Try
“Review the release threads, summarize blockers, and create issues for the
remaining checks.” Click a note or issue title to edit it, press Return to
save, or Esc to cancel. Status buttons update the issue directly. A linked
thread opens in the same project.

- `.roder/project/canvas.json` stores a versioned ordered list of typed
  components, not Markdown. Each has an `id`, `title`, and `content` tagged
  by `type`: `heading`, `note`, `decision`, `metric`, `issue`, or `thread`.
  An issue component references the SQLite row by integer ID. The canvas
  uses an optimistic revision check and atomic file replacement.
- `.roder/project/project.sqlite3` stores issue details, status, assignment,
  revisions, manager metadata, tool request IDs and worker activity. Thread
  transcripts remain in the normal Roder store. Keep these two project files
  together and out of source control if they contain private project data.
- The manager has seven host tools: `project_read`, `project_block`,
  `project_issue`, `project_threads`, `project_inspect`, `project_create`
  and `project_send`. It coordinates rather than editing code directly.
  Workers share the project folder. Sending starts an idle thread or steers
  a running one. Review assignments to avoid overlapping changes.
- Local Project turns inherit the Flash daemon's **Bypass** permissions.
  Coordinators and workers choose reversible defaults and verify routine work
  without asking for confirmation. They do not answer pending requests for
  you or override an explicit denial. Check **Project** settings for the
  current permission mode.
- Select the status line or sliders beside **Project** to open settings.
  **Model** and **Reasoning** open the coordinator thread's native pickers.
  Automatic reviews use its selection, not a separate hard-coded model.
- **Persistent** is the default review mode. Mark an authorized commitment
  **Doing** to keep it active across sessions. Flash checks unfinished issues
  even when no worker sends a completion notification. It skips linked workers
  that are still running. Unchanged issues back off from 2 minutes to 10
  minutes, 1 hour, 4 hours and then 12 hours. Changing an issue resets its
  checkpoint. Todo, Blocked and Done have no issue timer. **Workers only**
  disables issue timers but still reviews worker events.
- Each active issue has a rolling 24-hour planning horizon, renewed at
  12-hour boundaries. This is not a continuously running model call, and
  renewal never adds credits or raises the daily limit.
- **Auto reviews** are on by default, with a shared per-project limit of
  **24 manager reviews per UTC day**. Choose 6, 24, 96, or Pause. These
  settings persist across restarts. Reviews and worker turns use model
  credits; the count limits review turns, not worker turns or total cost.
  Flash checks after status notifications and once a minute while idle.
  Contacted workers can trigger one escalation and a later completion
  review. Multiple updates can share one review. Pause stops future reviews,
  not work already in progress. Pending work resumes when the manager is
  attached and budget is available. This is not an unattended daemon.
  SSH projects and third-party backends do not run the local manager.

### Local Git actions

Click the branch beside the folder path or choose **Switch Branch** in
the command palette to search local branches. **View Branch Changes**
shows tracked changes since the merge base with the detected default
branch, including edits in the working tree.

**Pull** fast-forwards from the configured upstream. **Sync** also pushes
local commits if ahead; it never force pushes. **Rebase** rewrites local
history onto the displayed base without pushing. Check the confirmation
target first. Commit or stash local changes before switching or updating.

### Thread actions

Hover over a sidebar thread and click **…**, or right-click a sidebar or
recent thread. With the menu open, press **R** to rename, **P** to pin or
unpin, or **A** to archive. Pinning uses the same **Bookmarked** section.
Use **Return** or **→** to enter a submenu and **Esc** or **←** to go back.
Available actions depend on the backend.

- **Fork** opens a separate conversation with a copy of the saved history.
- **Copy** copies the title, thread ID or a shell command to resume the
  conversation. Run an SSH thread’s command on its host.
- **Open in** switches to the thread in Flash or opens its local project
  folder in Finder or Terminal.
- **Move to project** changes the working folder of an idle local Roder
  thread. Pick an open project, a bookmarked project or another folder.
  The thread keeps its history, draft, pin and color. Project files stay in place.
- **Remove from** hides the thread in this Flash workspace. Search for
  **Restore thread** in **⌘K** with that project open to bring it back.
- **Archive** moves a local Roder thread into the archive. **Delete** asks
  for confirmation before permanently removing the conversation and draft.

Click a tab’s bookmark icon or press **⇧⌘B** to save the project. The
**Bookmarks** button beside the folder icon lets you reopen a closed project
or remove a bookmark. Bookmarks are shared across Flash windows. Drafts and
the selected thread are saved in the window that opened the project.

| Action | macOS shortcut |
| --- | --- |
| Show or hide the thread sidebar | **⌘B** |
| Start a thread in this project | **⌘T** |
| Split the focused pane right or down | **⌘D** or **⇧⌘D** |
| Focus the pane in a direction | **⌃⌘** + **←**, **→**, **↑** or **↓** |
| Expand the focused pane or restore the split layout | **⇧⌘Return** |
| Steer the running turn with the current draft | **⌘Return** |
| Bookmark or unbookmark the current project | **⇧⌘B** |
| Bookmark or unbookmark the current thread | **⌥⌘B** |
| Move the current thread up or down among open threads | **⌘⌥⇧[** or **⌘⌥⇧]** |
| Cycle open threads in this project | **⌘⇧[** or **⌘⇧]** |
| Previous / next bookmarked thread in this project | **⌘⇧↑** / **⌘⇧↓** |
| Jump to a bookmarked thread in saved order | **⌥⌘1–9** |
| Jump to a pending request or unread reply across open projects | **⌘⇧U** |
| Previous or next turn | **⌘⌥↑** or **⌘⌥↓** |
| Scroll one screen | **Page Up** or **Page Down** |
| Jump to the beginning or follow the latest reply | **⌘Home** or **⌘End** |
| Close the focused pane and detach its thread | **⌘W** |
| Close the project and detach its threads | **⌘⇧W** |
| Jump to a project | **⌘1–8** or **⌘9** for the last project |
| Cycle projects | **⌘[**, **⌘]**, **Ctrl-Tab** or **Ctrl-Shift-Tab** |
| Move the current project | **⌘⌥[** or **⌘⌥]** |

With focus in the project strip, **←** and **→** switch projects and
**Shift** with either arrow moves the current tab. **Shift-F10** opens the
current tab’s menu. **Escape** dismisses the menu or returns to
the composer. The **Ctrl-A** prefix accepts **C** for a new thread and
**N** or **P** for the next or previous project.

A blue dot marks an unread reply. Flash remembers it across restarts until
the latest reply is in view. **Needs approval** and **Needs answer** stay on
the thread until the request is resolved. Click the matching indicator in a
project tab to go straight to that thread, even with the sidebar hidden.
You can also search **approval**, **question** or **unread** in **⌘K**.

To approve or deny a tool request, click the action or select it using
**Tab** or the arrow keys and press **Return**. Typing **Y** or **N** has
no effect. For questions, **Previous** or **Esc** revisits the prior answer.
**Skip remaining** submits only the answers before the current question.

Closing the last thread also closes its project. Closing the last project
keeps its threads for the next launch. Use **Queue** to run a follow-up after
the current turn or **Steer now** (**⌘Return** on Mac) to send it into the current turn.

The **Plan** header shows how many steps are complete. Click it or press
**Ctrl+T** to collapse the checklist and keep the current step in view.
Set a thread objective with `/goal`. It stays pinned above the draft; hover
over it for the full text, usage and available commands. `/goal clear` removes it.

**Ctrl+P** switches between open threads and terminals across projects in this window,
including SSH projects. Type part of a thread title, project, path or status.
Requests and running threads come first, and the current thread appears last.
Use **↑/↓** or **Tab** to highlight, **Return** to switch, and **Esc** to cancel.

**⌘K** or **Ctrl+K** searches open projects, bookmarks, threads, commands and remote hosts.
**Ctrl+Shift+K** opens the thread commands.
Type **theme** and choose **Change theme**. Search by name or use the arrow
keys, then press **Return** or click a theme to apply it. **Esc** goes back
without changing colors. Flash saves the choice for future launches and
updates open tabs that have that theme. Project and user CSS files take
precedence over the bundled themes. At launch and when the system appearance
changes, Flash switches between light and dark versions of the selected theme.
Themes without a matching variant stay unchanged. Automatic switches do not
change the saved terminal theme.

Choose **Sandboxes → Boat** to reuse your [Boat CLI](https://docs.boat.dev/cli-reference)
sign-in or authenticate in the browser with Google or GitHub. Select a machine
to connect, open its desktop, stop it with a snapshot, or resume it and connect.
**New Boat machine** asks before provisioning a billable private machine for
one hour without importing your Boat environment. It opens the current GitHub
project when available, otherwise the remote home directory. Closing the picker
does not stop a machine that is being created.

For an existing machine choose **Set up current GitHub project and connect**,
or **Sandboxes → SSH → Set up project via SSH** for a trusted SSH host. Flash clones the origin's
default branch into the remote home directory or reuses the matching checkout
without changing branches. Local edits and credentials stay local. Private
repositories require Git access on the host. Model provider sign-in is separate.

To open a remote project, choose **Sandboxes → SSH**, pick an SSH config
alias, or enter `ssh://user@host:port/absolute/workspace`. Use the arrow keys
and Return to select. The remote login needs a trusted host key, key or agent
authentication, a writable home directory, gzip and either sha256sum or shasum.
Flash uploads the bundled server for the host's architecture over SSH, verifies
its SHA-256 and reuses the copy in `~/.local/share/roder/flash-server`.
The bundled Linux builds require glibc 2.35 or newer and system CA certificates.
The host can start without Roder installed. Opening a connection from an
updated Flash stages its matching build. A managed workspace daemon switches
builds once clients detach and active turns and queued work finish.
An independently started daemon keeps serving until its normal restart.
**⌘T** inherits the active host. Select a local folder in the strip or
the switcher to return to a local workspace. Successful destinations stay
in the picker.

Type `$` at the start of a word to find skills by name or description.
Type `@` to search installed plugins and workspace files on the active host.
Use **↑** and **↓** to browse, then **Tab**, **Return** or a click to insert
the selected reference. **Esc** dismisses suggestions and keeps the text.
During a turn, **Return** accepts a visible match before it can queue a message.

While a turn runs, Flash shows its reasoning summary or progress caption
only above the composer. The summary disappears when the turn ends and
stays out of the conversation when you reopen it. If no summary or caption
is available, the line says **Thinking**. A soft sheen moves
across the text while the turn runs. It stops for questions and approvals
and stays off when Reduce Motion is enabled.

Choose **View → Show FPS Counter** or press **⌘⇧F** (**Ctrl-Shift-F** on
Linux) to see workspace redraws per second and the longest gap between
redraws in the tab bar. Scroll a transcript or open the Ultra picker to
measure motion. The counter samples the last half second and shows **Idle**
when drawing stops. It measures GPUI redraws, which can be less frequent
than the display refresh rate.

Pass `--record-api-transcript FILE` to record traffic from all tabs into a
single JSONL file. With `--record-ui-frames`, it also saves semantic views
alongside the transcript in `FILE.frames/`.

The native end-to-end test uses a temporary workspace and the mock model.
With a macOS desktop and `cua-driver` available, run
`python3 e2e/gpui_resume.py /path/to/roder-flash`.
The same test accepts `--pi` to exercise the Pi process adapter with the
repository's external backend fixture, including selection, confirmation,
cancellation, multiline editing and restoring a pending request.

Press **Ctrl+M** in a chat to search models directly. Type to filter, use
the arrow keys to highlight a model, and press **Return** to select it.
Press **Esc** or **Ctrl+M** again to dismiss the picker.

Click the model in the composer to adjust reasoning effort. Drag the slider
and release to apply, or preview with the arrow keys and press **Return**.
**Esc** cancels a preview. Click the model name inside the popup or press
**Tab**, then **Return**, to search the provider catalog. Search by model name,
ID or provider. Hover over a model for its full ID. Selecting a new model applies
it immediately at its default effort. If the slider opens, you can adjust
effort or dismiss it without undoing the model change. Dots mark the available levels
on the solid blue slider. Ultra uses an animated gradient that respects
Reduce Motion on macOS.

Click the microphone to dictate into the current draft. Click the checkmark
or press **Return** to transcribe without sending. Click **×** or press
**Esc** to cancel. Switching tabs cancels dictation.
On macOS, Flash uses the system microphone unless you set a custom recording
command. Dictation uses your configured voice provider or, by default, your
Roder ChatGPT sign-in, then a configured speech API if not signed in.
Changing the chat model does not change the speech provider.
An explicit microphone click works even when the Space shortcut is off.
During a turn, the split arrow steers, the list with a plus queues a follow-up,
and the square stops the turn.

Scroll up to read earlier messages. Flash fetches older pages ahead of the
viewport and keeps your place when they arrive. Drag the right scrollbar or
click its track to move through loaded messages. Hover over the ticks on the
left to preview a prompt, reply and turn number. Scroll over the ticks for
finer control, then click to jump. The preview says **loaded** when more
turns are available. The percentage also refers to the loaded portion of the thread.

Press **⌘Home** to load the first saved message. **Esc** stops
the jump. **Retry history** retries a failed page. Click the down arrow in
the bottom-right corner or press **⌘End** to follow new output again.

Paste a screenshot with **⌘V** to attach it. A long draft scrolls inside
the composer. **⌘Delete** removes the selection or deletes to the start of
the line. Use **⌘Z** and **⇧⌘Z** to undo and redo.

Try “Plot latency before (42 ms) and after (18 ms).” Flash sends the Roder
agent a short rendering guide with each turn, including in resumed chats.
No skill installation is required. The guide applies to the Roder backend
only. Flash draws up to 48 unstacked bar values and displays other chart
types or larger series as tables.

Replies can include interactive [A2UI 1.0 cards](../roder-a2ui/README.md)
in `a2ui` fences. Flash’s system prompt points the Roder agent to the built-in
`$flash-a2ui` skill for chart and card examples on demand. Adjust fields directly in a card. A button that requests
an agent action inserts its message and selected context into the composer
for review. Only sending the draft starts a turn. Unsupported blocks stay
visible as copyable code.

Web links have a dotted underline and ↗. Click a local Markdown file link to
save a copy, **Shift-click** to copy its path, or **⌘-click** (Ctrl-click on
Windows and Linux) to reveal it. Absolute paths can point outside the project.
Remote sessions only copy paths.
Hover to see the destination or drag to select text. Tool activity stays
on one line until you expand it. Hover for the full summary or click to
inspect individual calls, diffs and raw input or output. For long edits
you can expand the full patch or copy it.
**F6** moves focus between the composer and the image
gallery. Use **Tab** to move between images and **Return** to open one.

During a turn, **Return** queues a follow-up above the composer. Each row
previews the message and its first attached image. Drag the message or its
grip onto another row to change the order. Hold near the top or bottom to
scroll a longer queue. **Esc** cancels the drag.

The daemon saves queued messages, attachments and their order for each
thread in the project's private backend directory. You can quit Flash while
work continues. Reopening the thread shows the remaining queue. If the
daemon itself restarts, it picks up the queue as soon as the thread is idle.
If it stopped during delivery and couldn't confirm whether the message
was accepted, the row says **Delivery interrupted**. Check the conversation,
then delete the row if it was sent or edit and resubmit it if needed.

Use **Steer** to send a follow-up into the running turn, or the trash icon
to delete it. Click the text to edit it in an empty composer. The **…** menu
also offers **Edit**, **Move up** and **Move down** where available.

Editing pauses dispatch for that thread. **Save** or **Return** replaces
the queued message and attachments in their original slot. **Cancel** or
**Esc** leaves the original unchanged. Closing the thread or quitting Flash
also cancels unsaved edits. A disconnected window releases its hold after
60 seconds without a queue refresh. Restarting the daemon releases the hold
immediately. If Flash loses the save acknowledgement, check the queue and
conversation before sending again.

Use **＋** or drop files into a conversation. Draft attachments appear in one
row. Scroll the row to see more files, or click an attachment's trash icon to
remove it. Images are sent as image inputs. Text documents retain their
contents and filenames. Other file types travel as named base64 data in text
context. Click a thumbnail to open the original in your
system’s default image viewer, drag it to the composer to reuse it, or drag it to Finder to
copy the original. Flash keeps dropped files under the configuration directory
in `desktop/attachments` so a saved draft can reopen after its source moves.

To stress paginated history and image restoration on macOS, run
`python3 e2e/gpui_long_history.py /path/to/roder-flash /path/to/roder --turns 8192 --hd --tool-gallery --finder`.
The test seeds a temporary thread, checks prefetch, scrubbing and turn jumps,
drags high-resolution PNGs to and from Finder, kills and reopens Flash, and
compares the submitted images with the originals. The Finder checks move the
pointer and activate temporary windows. Pass `--evidence DIR` to save a gallery screenshot.

To exercise project selection after replacing a running build, run
`python3 e2e/gpui_open_folder.py /path/to/roder-flash --replace-copy`.
The test replaces only a temporary copy, cancels and reopens the Flash
picker, opens a second project, and switches folders by path with **⌘K**.
Omit `--replace-copy` to exercise the system picker.

Validate the SSH flow on macOS with
`python3 e2e/gpui_ssh.py /path/to/roder-flash /path/to/roder`. This test starts
a private loopback sshd with temporary keys and exercises the installed UI,
including first-use installation, a dropped connection, deferred update and
reopening the remote thread. The test expects a packaged app.

To include additional hosts in a local macOS app bundle, pass one
`--server PLATFORM=/path/to/roder` argument per cross-built CLI to
`scripts/package-gpui.py`. The platform keys are `macos-aarch64`,
`macos-x86_64`, `linux-aarch64` and `linux-x86_64`. The script includes
the build machine's native CLI from beside the GPUI binary by default.

## ComputeSDK cloud sandboxes

Press **Ctrl+K** or **⌘K**, search for **API key**, and choose **ComputeSDK API key**.
Copy a ComputeSDK organization key and choose the clipboard action. Flash checks
sandbox access before replacing the local file. Clear the clipboard afterward.
Removing the file leaves the key valid at ComputeSDK and keeps sandboxes running.

You can also set `COMPUTE_API_KEY` for Flash and its local daemon, or save the key alone in
`~/.roder/compute-api-key` with file mode 0600. A custom Roder config directory
moves this file with it. The environment value takes precedence. Restart Flash and its daemon after first-time setup or environment changes.
Already registered sandbox tools read the saved file on each call. Configuring a key enables Roder's
`computesdk` MCP server for local Roder sessions, including the CLI.

Open **Sandboxes → ComputeSDK** in the project switcher. Refresh to see changes made
in chat. **Create small** uses your organization's default router and may incur
charges. Select a running sandbox and choose **Connect to sandbox**. Flash
installs the matching Roder server, checks its SHA-256 digest and attaches to
the remote workspace over private ComputeSDK process streams. Reconnecting
reuses the cached binary and workspace daemon. No public port is required.
The sandbox needs Python 3.8+, standard shell utilities, and a compatible
Linux runtime. Model access must be configured inside the sandbox.

**Set up current GitHub project and connect** clones the current GitHub origin
using the remote machine’s Git access. Local credentials and uncommitted changes
stay on your machine. The built-in `flash-sandboxes` skill and MCP tools handle
placement and lifecycle. Closing Flash leaves the sandbox running until its
timeout. Save results before confirming **Delete**.
