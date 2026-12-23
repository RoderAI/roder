use std::ffi::OsStr;
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::store::Record;
use anyhow::{Context, ensure};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use roder_api::backend::{BackendTerminalCursor, BackendTerminalFrame, BackendTerminalInput};
use tempfile::TempDir;

const MAX_INPUT_BYTES: usize = 256 * 1024;
const START_SIZE: PtySize = PtySize {
    rows: 32,
    cols: 100,
    pixel_width: 0,
    pixel_height: 0,
};

pub(crate) struct Pane {
    dir: TempDir,
    master: Box<dyn MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Box<dyn Child + Send + Sync>,
    parser: Arc<Mutex<vt100::Parser>>,
    exit_code: Option<i32>,
}

impl Pane {
    pub fn start(
        claude: &Path,
        record: &Record,
        mode: &str,
        session: (&str, &str),
        settings: &str,
        context_window: u32,
    ) -> anyhow::Result<Self> {
        let dir = tempfile::Builder::new().prefix("roder-claude-").tempdir()?;
        let pair = native_pty_system().openpty(START_SIZE)?;
        let mut reader = pair.master.try_clone_reader()?;
        let writer = Arc::new(Mutex::new(pair.master.take_writer()?));
        let mut command = CommandBuilder::new(claude);
        command.cwd(&record.cwd);
        for var in [
            "CLAUDECODE",
            "CLAUDE_CODE_ENTRYPOINT",
            "TMUX",
            "TMUX_PANE",
            "STY",
        ] {
            command.env_remove(var);
        }
        command.env("TERM", "xterm-256color");
        // The PTY sees ghost suggestions as text. Keep them out of the
        // composer so the empty-draft check cannot mistake them for input.
        command.env("CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION", "false");
        command.env("RODER_CLAUDE_TERMINAL_STATE", dir.path());
        // Claude Code caps this at what the model supports.
        if std::env::var_os("CLAUDE_CODE_AUTO_COMPACT_WINDOW").is_none() {
            command.env(
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
                context_window.to_string(),
            );
        }
        command.args([
            &format!("--model={}", record.model),
            &format!("--permission-mode={mode}"),
            session.0,
            session.1,
            "--settings",
            settings,
        ]);
        if let Some(effort) = &record.effort {
            command.arg(format!("--effort={effort}"));
        }
        let parser = Arc::new(Mutex::new(vt100::Parser::new(
            NonZeroU16::new(START_SIZE.rows).unwrap(),
            NonZeroU16::new(START_SIZE.cols).unwrap(),
            0,
        )));
        let parser_for_reader = parser.clone();
        let mut child = pair
            .slave
            .spawn_command(command)
            .context("launch Claude Code in a private PTY")?;
        drop(pair.slave);
        let thread = std::thread::Builder::new()
            .name("roder-claude-pty".into())
            .spawn(move || {
                let mut buffer = [0; 8192];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(size) => parser_for_reader.lock().unwrap().process(&buffer[..size]),
                        Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
            });
        if let Err(err) = thread {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err.into());
        }
        Ok(Self {
            dir,
            master: pair.master,
            writer,
            child,
            parser,
            exit_code: None,
        })
    }

    pub fn state_dir(&self) -> &Path {
        self.dir.path()
    }

    pub fn frame(&mut self) -> anyhow::Result<BackendTerminalFrame> {
        self.check_exit()?;
        let parser = self.parser.lock().unwrap();
        let screen = parser.screen();
        let (rows, columns) = screen.size();
        let (rows, columns) = (rows.get(), columns.get());
        let (row, column) = screen.cursor_position();
        let closed = self.exit_code.is_some();
        Ok(BackendTerminalFrame {
            columns,
            rows,
            lines: screen
                .rows(0, columns)
                .map(|line| line.trim_end().to_owned())
                .collect(),
            cursor: (!closed && !screen.hide_cursor())
                .then_some(BackendTerminalCursor { column, row }),
            closed,
            ready_for_turn: false,
            exit_code: self.exit_code,
        })
    }

    pub fn resize(&self, columns: u16, rows: u16) -> anyhow::Result<()> {
        ensure!(
            (20..=400).contains(&columns) && (8..=200).contains(&rows),
            "terminal size must be 20–400 columns by 8–200 rows"
        );
        let mut parser = self.parser.lock().unwrap();
        parser.set_size(
            NonZeroU16::new(rows).unwrap(),
            NonZeroU16::new(columns).unwrap(),
        );
        self.master.resize(PtySize {
            rows,
            cols: columns,
            ..START_SIZE
        })?;
        Ok(())
    }

    pub async fn input(&mut self, input: BackendTerminalInput) -> anyhow::Result<()> {
        match input {
            BackendTerminalInput::Text { text } => {
                validate_text(&text, false)?;
                self.write(text.into_bytes()).await
            }
            BackendTerminalInput::Paste { text } => self.paste(&text, false).await,
            BackendTerminalInput::Key { key } => self.key(&key).await,
            BackendTerminalInput::Command { .. } => {
                anyhow::bail!("terminal commands require an idle Claude session")
            }
        }
    }

    pub async fn submit(&mut self, text: &str) -> anyhow::Result<()> {
        self.paste(text, true).await
    }

    pub async fn key(&mut self, key: &str) -> anyhow::Result<()> {
        let application = self.parser.lock().unwrap().screen().application_cursor();
        let data = key_bytes(key, application)
            .with_context(|| format!("unsupported terminal key {key:?}"))?;
        self.write(data).await
    }

    async fn paste(&mut self, text: &str, submit: bool) -> anyhow::Result<()> {
        validate_text(text, true)?;
        let bracketed = self.parser.lock().unwrap().screen().bracketed_paste();
        ensure!(
            !text.contains('\n') || bracketed,
            "Claude Code has not enabled multiline paste"
        );
        let mut data = if bracketed {
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.as_bytes().to_vec()
        };
        if submit {
            data.push(b'\r');
        }
        self.write(data).await
    }

    async fn write(&mut self, data: Vec<u8>) -> anyhow::Result<()> {
        let writer = self.writer.clone();
        tokio::task::spawn_blocking(move || {
            let mut writer = writer.lock().unwrap();
            writer.write_all(&data)?;
            writer.flush()
        })
        .await??;
        Ok(())
    }

    fn check_exit(&mut self) -> anyhow::Result<()> {
        if self.exit_code.is_none()
            && let Some(status) = self.child.try_wait()?
        {
            self.exit_code = i32::try_from(status.exit_code()).ok().or(Some(-1));
        }
        Ok(())
    }

    pub async fn stop(&mut self) -> anyhow::Result<()> {
        self.check_exit()?;
        if self.exit_code.is_some() {
            return Ok(());
        }
        self.child.kill()?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline {
            self.check_exit()?;
            if self.exit_code.is_some() {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        anyhow::bail!("Claude Code did not exit after closing its private terminal")
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        if self.exit_code.is_none() {
            let _ = self.child.kill();
        }
    }
}

pub(crate) fn validate_text(text: &str, multiline: bool) -> anyhow::Result<()> {
    ensure!(
        text.len() <= MAX_INPUT_BYTES,
        "terminal input exceeds {MAX_INPUT_BYTES} bytes"
    );
    ensure!(
        !text
            .chars()
            .any(|ch| ch.is_control() && !(multiline && matches!(ch, '\n' | '\t'))),
        "terminal text contains control characters; use terminal keys for controls"
    );
    Ok(())
}

fn key_bytes(key: &str, application: bool) -> Option<Vec<u8>> {
    let arrow = |ch| format!("\x1b{}{ch}", if application { "O" } else { "[" }).into_bytes();
    let bytes: &[u8] = match key {
        "Up" => return Some(arrow('A')),
        "Down" => return Some(arrow('B')),
        "Right" => return Some(arrow('C')),
        "Left" => return Some(arrow('D')),
        "Enter" => b"\r",
        "Escape" => b"\x1b",
        "BSpace" => b"\x7f",
        "Tab" => b"\t",
        "BTab" => b"\x1b[Z",
        "Home" => b"\x1b[H",
        "End" => b"\x1b[F",
        "PPage" => b"\x1b[5~",
        "NPage" => b"\x1b[6~",
        "Insert" => b"\x1b[2~",
        "Delete" => b"\x1b[3~",
        "Space" => b" ",
        "F1" => b"\x1bOP",
        "F2" => b"\x1bOQ",
        "F3" => b"\x1bOR",
        "F4" => b"\x1bOS",
        "F5" => b"\x1b[15~",
        "F6" => b"\x1b[17~",
        "F7" => b"\x1b[18~",
        "F8" => b"\x1b[19~",
        "F9" => b"\x1b[20~",
        "F10" => b"\x1b[21~",
        "F11" => b"\x1b[23~",
        "F12" => b"\x1b[24~",
        _ => {
            if let Some([ch]) = key.strip_prefix("C-").map(str::as_bytes)
                && ch.is_ascii_alphabetic()
            {
                return Some(vec![ch.to_ascii_uppercase() & 0x1f]);
            }
            if let Some([ch]) = key.strip_prefix("M-").map(str::as_bytes)
                && ch.is_ascii_graphic()
            {
                return Some(vec![0x1b, *ch]);
            }
            if let [ch] = key.as_bytes()
                && ch.is_ascii_graphic()
            {
                return Some(vec![*ch]);
            }
            return None;
        }
    };
    Some(bytes.to_vec())
}

pub(crate) fn executable(cli_path: Option<&OsStr>) -> anyhow::Result<PathBuf> {
    which::which(cli_path.unwrap_or_else(|| OsStr::new("claude")))
        .context("Claude Code terminal backend requires the authenticated claude CLI")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_input_keeps_keys_and_text_distinct() {
        assert_eq!(key_bytes("Up", true).unwrap(), b"\x1bOA");
        assert_eq!(key_bytes("C-c", false).unwrap(), b"\x03");
        assert!(key_bytes("Enter ; kill-server", false).is_none());
        assert!(validate_text("first\nsecond", true).is_ok());
        assert!(validate_text("first\nsecond", false).is_err());
        assert!(validate_text("first\x1b[201~second", true).is_err());
    }
}
