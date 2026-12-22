//! Process input, output, and signals for `roder exec`.

use std::io::{IsTerminal, Read, Write};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::Context;
use tokio::sync::watch;

/// How long to wait for a caller to close stdin before saying what is awaited.
const STDIN_NOTICE_DELAY: Duration = Duration::from_secs(2);

/// Combines the prompt argument with piped input. Without a prompt argument,
/// or with `-`, stdin is the prompt. Beside one, it is added as context.
pub(super) fn resolve_prompt(
    prompt: Option<String>,
    prompt_from_stdin: bool,
) -> anyhow::Result<Option<String>> {
    if !prompt_from_stdin && std::io::stdin().is_terminal() {
        return Ok(prompt);
    }
    let input = read_stdin()?;
    Ok(Some(match prompt {
        Some(prompt) => with_piped_input(prompt, &input),
        None => input,
    }))
}

fn with_piped_input(prompt: String, input: &str) -> String {
    if input.trim().is_empty() {
        return prompt;
    }
    let newline = if input.ends_with('\n') { "" } else { "\n" };
    format!("{prompt}\n\n<stdin>\n{input}{newline}</stdin>")
}

fn read_stdin() -> anyhow::Result<String> {
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = std::io::stdin().read_to_end(&mut bytes).map(|_| bytes);
        let _ = done.send(read);
    });
    let read = result.recv_timeout(STDIN_NOTICE_DELAY).or_else(|_| {
        print_diagnostic(
            "reading piped input from stdin until it closes; redirect it from /dev/null if there is none",
        );
        result.recv()
    });
    let bytes = read
        .context("stdin reader stopped")?
        .context("read stdin")?;
    // Piped diffs and logs can hold bytes in other encodings.
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Like `eprintln!`, but a closed stderr is not a reason to crash.
pub(crate) fn print_diagnostic(message: impl std::fmt::Display) {
    let _ = writeln!(std::io::stderr(), "{message}");
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OutputState {
    Open,
    /// Everything was written.
    Drained,
    /// The reader went away, as in `roder exec --json ... | head -1`.
    Closed,
    Failed(String),
}

/// Writes output from its own thread, so a slow, stalled, or closed reader can
/// never block or crash the turn, nor keep a signal from interrupting it.
pub(crate) struct OutputWriter {
    queue: Option<mpsc::Sender<String>>,
    state: watch::Receiver<OutputState>,
}

impl OutputWriter {
    pub(crate) fn stdout() -> Self {
        Self::new(std::io::stdout())
    }

    fn new(mut target: impl Write + Send + 'static) -> Self {
        let (queue, chunks) = mpsc::channel::<String>();
        let (set_state, state) = watch::channel(OutputState::Open);
        std::thread::spawn(move || {
            let ended = chunks
                .iter()
                .try_for_each(|chunk| {
                    target.write_all(chunk.as_bytes())?;
                    target.flush()
                })
                .map_or_else(
                    |error| match error.kind() {
                        std::io::ErrorKind::BrokenPipe => OutputState::Closed,
                        _ => OutputState::Failed(error.to_string()),
                    },
                    |()| OutputState::Drained,
                );
            let _ = set_state.send(ended);
        });
        Self {
            queue: Some(queue),
            state,
        }
    }

    /// Queues text. Once the output is closed this does nothing.
    pub(crate) fn write(&self, text: String) {
        if let Some(queue) = &self.queue {
            let _ = queue.send(text);
        }
    }

    /// Resolves when output can no longer be written, with the reason.
    pub(crate) async fn stopped(&self) -> String {
        let mut state = self.state.clone();
        let ended = state
            .wait_for(|state| *state != OutputState::Open)
            .await
            .map_or(OutputState::Closed, |state| state.clone());
        match ended {
            OutputState::Failed(error) => format!("could not write output: {error}"),
            _ => "output was closed before the turn finished".to_string(),
        }
    }

    /// Waits until everything queued is written or the output is gone.
    pub(crate) async fn drain(&mut self) -> OutputState {
        self.queue = None;
        self.state
            .wait_for(|state| *state != OutputState::Open)
            .await
            .map_or(OutputState::Closed, |state| state.clone())
    }
}

/// Ctrl+C, and SIGTERM where it exists. A signal that arrives after this is
/// created is remembered until the next `received` call.
pub(super) struct StopSignals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
}

impl StopSignals {
    pub(super) fn listen() -> anyhow::Result<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            Ok(Self {
                interrupt: signal(SignalKind::interrupt()).context("listen for SIGINT")?,
                terminate: signal(SignalKind::terminate()).context("listen for SIGTERM")?,
            })
        }
        #[cfg(not(unix))]
        Ok(Self {})
    }

    pub(super) async fn received(&mut self) {
        #[cfg(unix)]
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
        #[cfg(not(unix))]
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piped_input_is_added_to_the_prompt_unless_it_is_blank() {
        assert_eq!(
            with_piped_input("review".into(), "+a\n"),
            "review\n\n<stdin>\n+a\n</stdin>"
        );
        assert_eq!(
            with_piped_input("review".into(), "+a"),
            "review\n\n<stdin>\n+a\n</stdin>"
        );
        assert_eq!(with_piped_input("review".into(), " \n"), "review");
    }

    struct Failing(std::io::ErrorKind);

    impl Write for Failing {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(self.0.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn writer_reports_a_closed_or_failed_output_and_ignores_later_writes() {
        let mut closed = OutputWriter::new(Failing(std::io::ErrorKind::BrokenPipe));
        closed.write("a".into());
        assert!(closed.stopped().await.contains("closed"));
        closed.write("b".into());
        assert_eq!(closed.drain().await, OutputState::Closed);

        let failed = OutputWriter::new(Failing(std::io::ErrorKind::StorageFull));
        failed.write("a".into());
        assert!(failed.stopped().await.contains("could not write output"));

        let mut healthy = OutputWriter::new(Vec::new());
        healthy.write("a".into());
        assert_eq!(healthy.drain().await, OutputState::Drained);
    }
}
