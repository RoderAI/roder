# Roder Desktop

A native GPUI workspace for [Roder](https://roder.sh). From the project directory,
run `cargo run -p roder-gpui`. Use **New tab** to start another thread and
**Threads** to open saved conversations. **Commands** opens the command palette.

The first tab starts a local app-server daemon for the workspace and selected
backend. Each tab attaches over an authenticated loopback connection. Closing
the window detaches the client. Reopen in the same directory with the same
configuration to restore tabs and reconnect to running turns.
