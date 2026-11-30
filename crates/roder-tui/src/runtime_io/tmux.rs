/// Env marker set on the one-time tmux respawn so we do not loop.
pub(super) const TMUX_KEYS_READY_ENV: &str = "RODER_TMUX_KEYS_READY";

/// Ensure this tmux pane can distinguish Shift+Enter from Enter.
///
/// tmux only applies `extended-keys` to panes created (or respawned) after the
/// option is set. When Roder starts in an existing pane with the option off,
/// we set the session options and respawn once into the same pane.
pub(super) fn tmux_ensure_extended_keys_for_shift_enter() -> anyhow::Result<()> {
    if std::env::var_os("TMUX").is_none() {
        return Ok(());
    }
    if std::env::var_os(TMUX_KEYS_READY_ENV).is_some() {
        // Pane was recreated with the right key mode; TerminalSession::enter
        // still installs the restore guard.
        return Ok(());
    }

    let mode = tmux_display("#{pane_key_mode}").unwrap_or_default();
    let already_ext = mode.starts_with("Ext");
    let keys = tmux_show_option("extended-keys").unwrap_or_else(|| "off".to_string());
    let format = tmux_show_option("extended-keys-format").unwrap_or_else(|| "xterm".to_string());
    if already_ext && keys == "always" && format == "csi-u" {
        return Ok(());
    }

    // Capture previous values for restore after the respawned process exits.
    // Persist them in env so the child guard can restore on exit.
    if std::env::var_os("RODER_TMUX_PREV_EXTENDED_KEYS").is_none() {
        // SAFETY: single-threaded startup before any threads spawn.
        unsafe {
            std::env::set_var("RODER_TMUX_PREV_EXTENDED_KEYS", &keys);
            std::env::set_var("RODER_TMUX_PREV_EXTENDED_KEYS_FORMAT", &format);
        }
    }

    let _ = tmux_set_option("extended-keys", "always");
    let _ = tmux_set_option("extended-keys-format", "csi-u");

    if already_ext {
        return Ok(());
    }

    tmux_respawn_self_for_extended_keys()?;
    // respawn -k replaces this process; if we get here, fall through and run
    // without enhanced keys (Ctrl+J still works for newlines).
    Ok(())
}

/// `sh` wrapper that makes the respawned process inherit the launching
/// environment: it sources the handoff script (`$0`), deletes the script and its
/// private directory, then execs roder with the original arguments. The
/// utilities are absolute because sourcing restores the launcher's `PATH`.
#[cfg(unix)]
pub(super) const RESPAWN_WRAPPER: &str =
    r#". "$0"; /bin/rm -f -- "$0"; /bin/rmdir -- "${0%/*}" 2>/dev/null; exec "$@""#;

/// Shell script that re-exports this process's environment.
///
/// `tmux respawn-pane` starts the new process with the tmux *server's*
/// environment, not the environment of the process it replaces. Without this,
/// anything exported only in the shell that launched roder (provider API keys,
/// `--config-dir` overrides, direnv or mise values) vanishes on the respawn and
/// the relaunched TUI reports its credentials as missing.
///
/// The values travel in a private file rather than as `respawn-pane -e` argv
/// entries, which any local user can read from the process list, and values are
/// written as raw bytes so non-UTF-8 values survive. `TMUX` and `TMUX_PANE`
/// stay owned by tmux.
#[cfg(unix)]
pub(super) fn respawn_env_script(
    env: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;

    let mut script = Vec::new();
    for (key, value) in env {
        let name = key.as_bytes();
        let valid_name = name
            .first()
            .is_some_and(|first| first.is_ascii_alphabetic() || *first == b'_')
            && name
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
        if !valid_name
            || name == b"TMUX"
            || name == b"TMUX_PANE"
            || name == TMUX_KEYS_READY_ENV.as_bytes()
        {
            continue;
        }
        script.extend_from_slice(b"export ");
        script.extend_from_slice(name);
        script.extend_from_slice(b"='");
        for byte in value.as_bytes() {
            if *byte == b'\'' {
                script.extend_from_slice(b"'\\''");
            } else {
                script.push(*byte);
            }
        }
        script.extend_from_slice(b"'\n");
    }
    script
}

/// Writes `script` to a fresh `0600` file inside a fresh `0700` directory and
/// returns the file's path.
#[cfg(unix)]
fn write_respawn_env_file(script: &[u8]) -> anyhow::Result<std::path::PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let dir = std::env::temp_dir().join(format!(
        "roder-tmux-respawn-{}-{unique}",
        std::process::id()
    ));
    std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let path = dir.join("env.sh");
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut file| file.write_all(script));
    if let Err(err) = written {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(err.into());
    }
    Ok(path)
}

/// tmux only exists on unix; elsewhere there is nothing to respawn.
#[cfg(not(unix))]
fn tmux_respawn_self_for_extended_keys() -> anyhow::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn tmux_respawn_self_for_extended_keys() -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env_file = write_respawn_env_file(&respawn_env_script(std::env::vars_os()))?;

    let mut cmd = std::process::Command::new("tmux");
    cmd.arg("respawn-pane");
    cmd.arg("-k");
    cmd.arg("-e");
    cmd.arg(format!("{TMUX_KEYS_READY_ENV}=1"));
    // Preserve cwd.
    if let Ok(cwd) = std::env::current_dir() {
        cmd.arg("-c");
        cmd.arg(cwd);
    }
    cmd.arg("--");
    cmd.args(["/bin/sh", "-c", RESPAWN_WRAPPER]);
    cmd.arg(&env_file);
    cmd.arg(exe);
    cmd.args(args);
    let status = cmd.status();
    if status.as_ref().is_ok_and(|status| status.success()) {
        // Parent is being replaced; exit so we do not double-run the TUI.
        std::process::exit(0);
    }
    // The wrapper never ran, so nothing else will remove the secrets file.
    let _ = std::fs::remove_file(&env_file);
    if let Some(dir) = env_file.parent() {
        let _ = std::fs::remove_dir(dir);
    }
    status?;
    Ok(())
}

/// While Roder is full-screen inside tmux, force modified-key reporting so
/// Shift+Enter reaches the app as a distinct key event.
///
/// Restores the previous session values on exit. No-op when not running under
/// tmux or when the `tmux` binary is unavailable.
pub(super) struct TmuxExtendedKeysGuard {
    previous_keys: Option<String>,
    previous_format: Option<String>,
    active: bool,
}

impl TmuxExtendedKeysGuard {
    pub(super) fn apply() -> Self {
        if std::env::var_os("TMUX").is_none() {
            return Self {
                previous_keys: None,
                previous_format: None,
                active: false,
            };
        }
        Self::apply_options_only()
    }

    fn apply_options_only() -> Self {
        let previous_keys = std::env::var("RODER_TMUX_PREV_EXTENDED_KEYS")
            .ok()
            .or_else(|| tmux_show_option("extended-keys"))
            .unwrap_or_else(|| "off".to_string());
        let previous_format = std::env::var("RODER_TMUX_PREV_EXTENDED_KEYS_FORMAT")
            .ok()
            .or_else(|| tmux_show_option("extended-keys-format"))
            .unwrap_or_else(|| "xterm".to_string());
        // `always` reports modified keys even without a keyboard-protocol
        // negotiation. `csi-u` matches Kitty-style CSI 13;2u that crossterm
        // already parses (the xterm form CSI 27;2;13~ is dropped by 0.29).
        let set_keys = tmux_set_option("extended-keys", "always");
        let set_format = tmux_set_option("extended-keys-format", "csi-u");
        if !set_keys && !set_format {
            return Self {
                previous_keys: None,
                previous_format: None,
                active: false,
            };
        }
        Self {
            previous_keys: Some(previous_keys),
            previous_format: Some(previous_format),
            active: true,
        }
    }

    pub(super) fn restore(&mut self) {
        if !self.active {
            return;
        }
        if let Some(value) = self.previous_keys.take() {
            let _ = tmux_set_option("extended-keys", &value);
        }
        if let Some(value) = self.previous_format.take() {
            let _ = tmux_set_option("extended-keys-format", &value);
        }
        self.active = false;
    }
}

impl Drop for TmuxExtendedKeysGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

fn tmux_show_option(name: &str) -> Option<String> {
    let output = std::process::Command::new("tmux")
        .args(["show-options", "-qv", name])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if value.is_empty() { None } else { Some(value) }
}

fn tmux_set_option(name: &str, value: &str) -> bool {
    std::process::Command::new("tmux")
        .args(["set-option", name, value])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn tmux_display(format: &str) -> Option<String> {
    let output = std::process::Command::new("tmux")
        .args(["display-message", "-p", format])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if value.is_empty() { None } else { Some(value) }
}
