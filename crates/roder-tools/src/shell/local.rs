//! Local execution for the `shell` tool: returns when the command's process
//! exits (not when its pipes close), and keeps partial output on timeout.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::task::JoinHandle;

use crate::command_shell::{ProcessGroupKillOnDrop, kill_process_group};

/// Per-stream capture cap; the tail is kept when a stream exceeds it.
const MAX_CAPTURE_BYTES: usize = 1024 * 1024;
/// How long readers may keep draining after the command exits or is killed.
/// Background jobs that still hold the pipe after this are not waited for.
const DRAIN_GRACE: Duration = Duration::from_millis(200);

pub(super) struct LocalOutput {
    pub(super) exit_code: i32,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
    pub(super) timed_out: bool,
}

/// Runs `process` until it exits or `timeout` elapses. On timeout, the whole
/// process group is killed and the output captured so far is returned. On a
/// normal exit, the group is left alone so intentionally backgrounded jobs
/// survive; their later output is discarded rather than left to SIGPIPE them.
pub(super) async fn run_local(
    mut process: Command,
    timeout: Duration,
) -> std::io::Result<LocalOutput> {
    process
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = process.spawn()?;
    // The tool child runs in its own session, so `kill_on_drop` alone would
    // only kill the shell; this guard takes the rest of the group with it if
    // the call is cancelled or times out.
    let mut kill_group = ProcessGroupKillOnDrop::new(child.id());
    let stdout = Capture::spawn(child.stdout.take());
    let stderr = Capture::spawn(child.stderr.take());

    let (status, timed_out) = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(status) => (status, false),
        // The command may have exited just before the deadline; keep its real
        // status and leave any background processes it started alone.
        Err(_) => match child.try_wait() {
            Ok(Some(status)) => (Ok(status), false),
            _ => {
                if let Some(pid) = child.id() {
                    kill_process_group(pid);
                }
                let _ = child.kill().await;
                (child.wait().await, true)
            }
        },
    };
    let status = status?;
    if timed_out || status.code().is_some() {
        // Completed normally (background jobs may be intentional), or the
        // group was already killed above.
        kill_group.disarm();
    }
    let exit_code = if timed_out {
        -1
    } else {
        status
            .code()
            .unwrap_or_else(|| if status.success() { 0 } else { -1 })
    };

    let grace = tokio::time::Instant::now() + DRAIN_GRACE;
    let stdout = stdout.finish(grace).await;
    let stderr = stderr.finish(grace).await;
    Ok(LocalOutput {
        exit_code,
        stdout,
        stderr,
        timed_out,
    })
}

/// One pipe's reader task and the bytes it has captured so far.
struct Capture {
    buffer: Arc<Mutex<Vec<u8>>>,
    /// Set once the caller has taken its snapshot; later reads are discarded.
    detached: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
}

impl Capture {
    fn spawn<R>(reader: Option<R>) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
    {
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let detached = Arc::new(AtomicBool::new(false));
        let reader = reader.map(|mut reader| {
            let buffer = buffer.clone();
            let detached = detached.clone();
            tokio::spawn(async move {
                let mut chunk = [0_u8; 8192];
                loop {
                    match reader.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) if !detached.load(Ordering::Acquire) => {
                            let mut buffer = buffer.lock().unwrap_or_else(|err| err.into_inner());
                            buffer.extend_from_slice(&chunk[..n]);
                            // Trim in batches so a long stream is not shifted
                            // by a full cap's worth of bytes on every chunk.
                            if buffer.len() > 2 * MAX_CAPTURE_BYTES {
                                keep_tail(&mut buffer, MAX_CAPTURE_BYTES);
                            }
                        }
                        Ok(_) => {}
                    }
                }
            })
        });
        Self {
            buffer,
            detached,
            reader,
        }
    }

    /// Waits until the reader reaches EOF or `deadline`, then returns the
    /// captured bytes. A reader still blocked on a pipe held open by a
    /// background job keeps running and discarding output until EOF.
    async fn finish(mut self, deadline: tokio::time::Instant) -> Vec<u8> {
        if let Some(reader) = self.reader.as_mut() {
            let _ = tokio::time::timeout_at(deadline, reader).await;
        }
        self.detached.store(true, Ordering::Release);
        let mut buffer =
            std::mem::take(&mut *self.buffer.lock().unwrap_or_else(|err| err.into_inner()));
        keep_tail(&mut buffer, MAX_CAPTURE_BYTES);
        buffer
    }
}

impl Drop for Capture {
    /// A cancelled call never takes its snapshot; stop buffering for it.
    fn drop(&mut self) {
        self.detached.store(true, Ordering::Release);
    }
}

/// Drops leading bytes so at most `max_bytes` remain, starting on a UTF-8
/// character boundary where possible.
fn keep_tail(buffer: &mut Vec<u8>, max_bytes: usize) {
    if buffer.len() <= max_bytes {
        return;
    }
    let mut start = buffer.len() - max_bytes;
    while start < buffer.len() && (buffer[start] & 0b1100_0000) == 0b1000_0000 {
        start += 1;
    }
    buffer.drain(..start);
}

#[cfg(test)]
mod tests {
    use super::keep_tail;

    #[test]
    fn keep_tail_drops_the_head_on_a_char_boundary() {
        let mut buffer = format!("{}tail", "é".repeat(4)).into_bytes();
        keep_tail(&mut buffer, 5);
        assert_eq!(buffer, b"tail");

        let mut short = b"abc".to_vec();
        keep_tail(&mut short, 5);
        assert_eq!(short, b"abc");
    }
}
