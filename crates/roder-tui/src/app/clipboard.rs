use std::ffi::OsStr;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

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

/// Put the pixels on the clipboard as PNG, the one format every platform's tools accept.
pub(super) async fn copy_image_to_clipboard(path: PathBuf) -> anyhow::Result<()> {
    let png = tokio::task::spawn_blocking(move || png_copy(&path)).await??;
    #[cfg(target_os = "macos")]
    {
        let script = "on run argv\nset the clipboard to (read (POSIX file (item 1 of argv)) as \u{ab}class PNGf\u{bb})\nend run";
        run_with_input(
            Command::new("osascript")
                .args(["-e", script])
                .arg(png.path()),
            &[],
        )
        .await
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let bytes = tokio::fs::read(png.path()).await?;
        for (program, args) in [
            ("wl-copy", &["--type", "image/png"][..]),
            ("xclip", &["-selection", "clipboard", "-t", "image/png"][..]),
        ] {
            if pipe_to_command(program, args, &bytes).await.is_ok() {
                return Ok(());
            }
        }
        anyhow::bail!("copying images needs wl-copy or xclip")
    }
    #[cfg(windows)]
    {
        let script = "$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
            $i=[System.Drawing.Image]::FromFile($env:RODER_COPY_IMAGE); \
            [System.Windows.Forms.Clipboard]::SetImage($i); $i.Dispose()";
        run_with_input(
            Command::new("powershell")
                .args(["-NoProfile", "-STA", "-Command", script])
                .env("RODER_COPY_IMAGE", png.path()),
            &[],
        )
        .await
    }
}

fn png_copy(path: &Path) -> anyhow::Result<tempfile::NamedTempFile> {
    let image = super::media::decode_image(path).map_err(anyhow::Error::msg)?;
    let mut file = tempfile::Builder::new().suffix(".png").tempfile()?;
    image.write_to(
        &mut std::io::BufWriter::new(file.as_file_mut()),
        image::ImageFormat::Png,
    )?;
    Ok(file)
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
        if pipe_to_command(program, args, text.as_bytes())
            .await
            .is_ok()
        {
            return Ok(());
        }
    }
    anyhow::bail!("no clipboard command available")
}

async fn copy_to_tmux_buffer(text: &str) -> anyhow::Result<()> {
    pipe_to_command("tmux", &["load-buffer", "-"], text.as_bytes()).await
}

async fn pipe_to_command(program: &str, args: &[&str], input: &[u8]) -> anyhow::Result<()> {
    run_with_input(Command::new(program).args(args), input).await
}

async fn run_with_input(command: &mut Command, input: &[u8]) -> anyhow::Result<()> {
    let program = command
        .as_std()
        .get_program()
        .to_string_lossy()
        .into_owned();
    let mut child = command
        .kill_on_drop(true)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input).await?;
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
    fn copied_images_are_reencoded_as_png() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("photo.jpg");
        image::RgbImage::from_pixel(4, 3, image::Rgb([30, 40, 50]))
            .save(&source)
            .unwrap();
        let copy = png_copy(&source).unwrap();
        let bytes = std::fs::read(copy.path()).unwrap();
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::Png
        );
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (4, 3));
        assert!(png_copy(&dir.path().join("missing.png")).is_err());
    }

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
