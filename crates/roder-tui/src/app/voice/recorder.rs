use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::task::JoinHandle;

use super::{RECORDER_INTERRUPT_TIMEOUT, RECORDER_TERMINATE_TIMEOUT};

pub(super) fn auto_record_command() -> Option<String> {
    if let Some(rec) = find_recorder("rec") {
        return Some(format!("{rec} -q -t wav -"));
    }
    if cfg!(target_os = "macos")
        && let Some(ffmpeg) = find_recorder("ffmpeg")
    {
        return Some(format!(
            "{ffmpeg} -hide_banner -loglevel error -f avfoundation -i ':0' -ac 1 -ar 16000 -f wav pipe:1"
        ));
    }
    if cfg!(target_os = "linux")
        && let Some(arecord) = find_recorder("arecord")
    {
        return Some(format!("{arecord} -q -f S16_LE -r 16000 -c 1 -t wav -"));
    }
    None
}

fn find_recorder(command: &str) -> Option<String> {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    if std::env::split_paths(&path_var).any(|dir| dir.join(command).is_file()) {
        return Some(command.to_owned());
    }
    // Finder-launched apps often have only the system PATH.
    #[cfg(target_os = "macos")]
    for prefix in ["/opt/homebrew/bin", "/usr/local/bin"] {
        let path = format!("{prefix}/{command}");
        if std::path::Path::new(&path).is_file() {
            return Some(path);
        }
    }
    None
}

#[derive(Debug)]
pub(super) enum Recorder {
    Command(CommandRecorder),
    #[cfg(target_os = "macos")]
    Native(super::microphone::Microphone),
}

#[derive(Debug)]
pub(super) struct CommandRecorder {
    child: Child,
    stdout: JoinHandle<std::io::Result<Vec<u8>>>,
    stderr: JoinHandle<std::io::Result<Vec<u8>>>,
}

impl Recorder {
    pub(super) fn exit_status(&mut self) -> Option<std::process::ExitStatus> {
        match self {
            Self::Command(recorder) => recorder.child.try_wait().ok().flatten(),
            #[cfg(target_os = "macos")]
            Self::Native(_) => None,
        }
    }

    pub(super) fn failed(&mut self) -> bool {
        #[cfg(target_os = "macos")]
        if let Self::Native(mic) = self {
            return mic.sample().is_err();
        }
        self.exit_status().is_some_and(|s| !s.success())
    }

    pub(super) fn waveform(&self) -> Option<[u8; 64]> {
        match self {
            Self::Command(_) => None,
            #[cfg(target_os = "macos")]
            Self::Native(mic) => Some(mic.waveform),
        }
    }
}

pub(super) fn spawn_recording_command(command: &str) -> anyhow::Result<Recorder> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let exec_command = format!("exec {command}");
    let mut child = Command::new(shell)
        .arg("-lc")
        .arg(exec_command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    // Drain both pipes during capture. Waiting until Stop to read them can
    // block a recorder after just a few seconds of uncompressed audio.
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("recording command stdout unavailable"))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow::anyhow!("recording command stderr unavailable"))?;
    let stdout_task = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).await.map(|_| bytes)
    });
    let stderr_task = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).await.map(|_| bytes)
    });

    Ok(Recorder::Command(CommandRecorder {
        child,
        stdout: stdout_task,
        stderr: stderr_task,
    }))
}

pub(super) async fn finish_recording(mut recorder: Recorder) -> anyhow::Result<Vec<u8>> {
    let failed_before_stop = recorder.exit_status().is_some_and(|s| !s.success());
    let mut recorder = match recorder {
        Recorder::Command(command) => command,
        #[cfg(target_os = "macos")]
        Recorder::Native(mic) => return mic.finish(),
    };
    drop(recorder.child.stdin.take());
    request_recorder_stop(&mut recorder.child).await?;
    let status = wait_for_recorder_exit(&mut recorder.child).await?;
    let stdout = read_pipe_task(recorder.stdout).await?;
    let stderr = read_pipe_task(recorder.stderr).await?;
    if failed_before_stop || (stdout.is_empty() && !status.success() && !stderr.is_empty()) {
        if stderr.is_empty() {
            anyhow::bail!("recording command exited with {status}");
        }
        anyhow::bail!("{}", String::from_utf8_lossy(&stderr).trim());
    }
    Ok(stdout)
}

async fn request_recorder_stop(child: &mut Child) -> anyhow::Result<()> {
    if child.id().is_none() {
        return Ok(());
    }
    if let Err(err) = send_recorder_signal(child, "INT").await
        && child.try_wait()?.is_none()
    {
        return Err(err);
    }
    Ok(())
}

async fn wait_for_recorder_exit(child: &mut Child) -> anyhow::Result<std::process::ExitStatus> {
    match tokio::time::timeout(RECORDER_INTERRUPT_TIMEOUT, child.wait()).await {
        Ok(status) => return Ok(status?),
        Err(_) => {
            if let Err(err) = send_recorder_signal(child, "TERM").await
                && child.try_wait()?.is_none()
            {
                return Err(err);
            }
        }
    }
    match tokio::time::timeout(RECORDER_TERMINATE_TIMEOUT, child.wait()).await {
        Ok(status) => Ok(status?),
        Err(_) => {
            child.kill().await?;
            Ok(child.wait().await?)
        }
    }
}

async fn send_recorder_signal(child: &Child, signal: &str) -> anyhow::Result<()> {
    let Some(pid) = child.id() else {
        return Ok(());
    };
    #[cfg(unix)]
    {
        let status = Command::new("kill")
            .arg(format!("-{signal}"))
            .arg(pid.to_string())
            .status()
            .await?;
        if !status.success() {
            anyhow::bail!("failed to send SIG{signal} to recorder process {pid}");
        }
    }
    #[cfg(not(unix))]
    {
        let _ = signal;
        let _ = pid;
    }
    Ok(())
}

async fn read_pipe_task(
    task: tokio::task::JoinHandle<std::io::Result<Vec<u8>>>,
) -> anyhow::Result<Vec<u8>> {
    match tokio::time::timeout(Duration::from_secs(1), task).await {
        Ok(result) => Ok(result??),
        Err(_) => Ok(Vec::new()),
    }
}
