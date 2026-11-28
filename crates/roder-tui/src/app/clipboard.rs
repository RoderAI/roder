use std::ffi::OsStr;
use std::io::{IsTerminal, Write};

use anyhow::Context;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

pub(super) async fn copy_selection_to_clipboards(text: &str) -> anyhow::Result<()> {
    let in_tmux = std::env::var_os("TMUX").is_some();
    let in_rex = std::env::var_os("TERM_PROGRAM").as_deref() == Some(OsStr::new("rex"))
        || std::env::var_os("TERM").as_deref() == Some(OsStr::new("xterm-rex"));
    let stdout = std::io::stdout();
    if in_rex && !in_tmux && stdout.is_terminal() {
        return write_terminal_clipboard(&mut stdout.lock(), text)
            .context("sending text to the Rex clipboard");
    }

    let mut errors = Vec::new();
    if let Err(err) = copy_to_system_clipboard(text).await {
        errors.push(err.to_string());
    }
    if in_tmux && let Err(err) = copy_to_tmux_buffer(text).await {
        errors.push(err.to_string());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        anyhow::bail!(errors.join("; "))
    }
}

fn write_terminal_clipboard(output: &mut impl Write, text: &str) -> std::io::Result<()> {
    let encoded = BASE64_STANDARD.encode(text);
    write!(output, "\x1b]52;c;{encoded}\x07")?;
    output.flush()
}

async fn copy_to_system_clipboard(text: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    let candidates: &[(&str, &[&str])] = &[("pbcopy", &[])];
    #[cfg(all(unix, not(target_os = "macos")))]
    let candidates: &[(&str, &[&str])] = &[
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    #[cfg(windows)]
    let candidates: &[(&str, &[&str])] = &[("clip", &[])];

    for (program, args) in candidates {
        if pipe_to_command(program, args, text).await.is_ok() {
            return Ok(());
        }
    }
    anyhow::bail!("no clipboard command available")
}

async fn copy_to_tmux_buffer(text: &str) -> anyhow::Result<()> {
    pipe_to_command("tmux", &["load-buffer", "-"], text).await
}

async fn pipe_to_command(program: &str, args: &[&str], text: &str) -> anyhow::Result<()> {
    let mut child = Command::new(program)
        .kill_on_drop(true)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes()).await?;
    }
    let status = child.wait().await?;
    if status.success() {
        Ok(())
    } else {
        anyhow::bail!("{program} exited with {status}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc52_copies_the_original_text_as_one_encoded_payload() {
        let text = "λ\t  \r\n\x1b]52;c;test\x07";
        let mut output = Vec::new();
        write_terminal_clipboard(&mut output, text).unwrap();

        let encoded = output
            .strip_prefix(b"\x1b]52;c;")
            .unwrap()
            .strip_suffix(b"\x07")
            .unwrap();
        assert_eq!(BASE64_STANDARD.decode(encoded).unwrap(), text.as_bytes());
    }
}
