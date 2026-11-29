use std::collections::VecDeque;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::time::timeout;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) struct Rpc {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Lines<BufReader<ChildStdout>>,
    next_id: u64,
    pending: VecDeque<Value>,
}

pub(crate) enum Mode {
    Persistent,
    Ephemeral,
    Probe,
}

impl Rpc {
    pub(crate) fn spawn(
        program: &Path,
        cwd: &Path,
        mode: Mode,
        session: Option<&Path>,
    ) -> anyhow::Result<Self> {
        let mut command = Command::new(program);
        command.args(["--mode", "rpc"]);
        if matches!(mode, Mode::Ephemeral | Mode::Probe) {
            ensure!(
                session.is_none(),
                "an ephemeral Pi process cannot open a saved session"
            );
            command.arg("--no-session");
        }
        if matches!(mode, Mode::Probe) {
            // Do not open a saved session, activate project resources, or
            // connect MCP servers merely to populate the model picker.
            command.args(["--no-approve", "--no-mcp"]);
        }
        if let Some(session) = session {
            command.arg("--session").arg(session);
        }
        let mut child = command
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| {
                format!(
                    "could not start Pi ({}) in {}; install the Pi coding agent and make `pi` available on PATH",
                    program.display(),
                    cwd.display()
                )
            })?;
        let stdin = child.stdin.take().context("Pi stdin was not piped")?;
        let stdout = child.stdout.take().context("Pi stdout was not piped")?;
        Ok(Self {
            child,
            stdin: Some(stdin),
            stdout: BufReader::new(stdout).lines(),
            next_id: 0,
            pending: VecDeque::new(),
        })
    }

    async fn write(&mut self, value: &Value) -> anyhow::Result<()> {
        let mut bytes = serde_json::to_vec(value)?;
        bytes.push(b'\n');
        self.stdin
            .as_mut()
            .context("Pi RPC input is closed")?
            .write_all(&bytes)
            .await
            .context("writing Pi RPC command")
    }

    pub(crate) async fn submit(&mut self, mut request: Value) -> anyhow::Result<String> {
        self.next_id += 1;
        let id = self.next_id.to_string();
        request["id"] = json!(id);
        match timeout(REQUEST_TIMEOUT, self.write(&request)).await {
            Ok(result) => result?,
            Err(_) => {
                // A short write may have left a partial JSON record in the pipe.
                let _ = self.child.start_kill();
                bail!("timed out writing Pi RPC command");
            }
        }
        Ok(id)
    }

    pub(crate) async fn request(&mut self, request: Value) -> anyhow::Result<Value> {
        self.request_with_timeout(request, REQUEST_TIMEOUT).await
    }

    pub(crate) async fn request_with_timeout(
        &mut self,
        request: Value,
        response_timeout: Duration,
    ) -> anyhow::Result<Value> {
        let command = request["type"]
            .as_str()
            .context("missing Pi command type")?
            .to_owned();
        let response = timeout(response_timeout, async {
            let id = self.submit(request).await?;
            loop {
                let record = self.read_record().await?;
                if record["type"] == "response" && record["id"] == id {
                    break Ok::<_, anyhow::Error>(record);
                }
                if requires_dialog_response(&record) {
                    // Synchronous startup/configuration requests cannot yield
                    // to the app-server UI. Prompt submission uses `submit`.
                    let id = record["id"]
                        .as_str()
                        .context("Pi extension dialog is missing its ID")?;
                    self.dialog_response(json!({"id": id, "cancelled": true}))
                        .await?;
                    continue;
                }
                self.pending.push_back(record);
            }
        })
        .await;
        let response = match response {
            Ok(result) => result?,
            Err(_) => {
                // The command may have run even if its response was lost.
                let _ = self.child.start_kill();
                bail!("timed out waiting for Pi RPC {command}");
            }
        };
        Ok(response_data(&response, &command)?.clone())
    }

    async fn read_record(&mut self) -> anyhow::Result<Value> {
        // Lines::next_line is cancellation-safe: app-server polls events and
        // user commands in the same select loop.
        let line = self
            .stdout
            .next_line()
            .await
            .context("reading Pi RPC stdout")?
            .context("Pi RPC process closed stdout")?;
        serde_json::from_str(&line).context("invalid JSON from Pi RPC stdout")
    }

    pub(crate) async fn next_record(&mut self) -> anyhow::Result<Value> {
        match self.pending.pop_front() {
            Some(record) => Ok(record),
            None => self.read_record().await,
        }
    }

    pub(crate) async fn dialog_response(&mut self, mut response: Value) -> anyhow::Result<()> {
        response["type"] = json!("extension_ui_response");
        match timeout(REQUEST_TIMEOUT, self.write(&response)).await {
            Ok(result) => result,
            Err(_) => {
                let _ = self.child.start_kill();
                bail!("timed out responding to Pi extension dialog");
            }
        }
    }

    pub(crate) async fn shutdown(&mut self) -> anyhow::Result<()> {
        self.stdin.take();
        // Drain stdout while Pi shuts down so pending writes cannot delay exit.
        if !matches!(
            timeout(SHUTDOWN_TIMEOUT, async {
                while self.stdout.next_line().await?.is_some() {}
                self.child.wait().await
            })
            .await,
            Ok(Ok(_))
        ) {
            self.child.kill().await.context("stopping Pi RPC process")?;
        }
        Ok(())
    }
}

pub(crate) fn response_data<'a>(response: &'a Value, command: &str) -> anyhow::Result<&'a Value> {
    ensure!(response["command"] == command, "mismatched Pi RPC response");
    ensure!(
        response["success"] == true,
        "Pi {command}: {}",
        response["error"].as_str().unwrap_or("command failed")
    );
    Ok(&response["data"])
}

pub(crate) fn requires_dialog_response(record: &Value) -> bool {
    record["type"] == "extension_ui_request"
        && matches!(
            record["method"].as_str(),
            Some("select" | "confirm" | "input" | "editor")
        )
}
