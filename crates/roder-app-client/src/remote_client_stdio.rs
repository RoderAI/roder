//! A framed RPC stream inside an authenticated SSH process. Only the remote
//! bridge owns the controller credentials for its workspace daemon.
mod bootstrap;
mod compute;
pub use compute::Compute;

use crate::{
    AppClient, RemoteAppClient,
    agent_node::{NODE_EVENT_METHOD, frames::send_message},
};
use anyhow::{Context, Result};
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::Role},
};

pub(crate) trait SocketIo: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> SocketIo for T {}
pub(crate) type Socket = WebSocketStream<Box<dyn SocketIo>>;
const GREETING: &str = "roder-flash-ssh/1";

#[derive(Clone)]
pub enum RemoteShell {
    OpenSsh(Vec<String>),
    Boat(String),
    Compute(Compute),
}

/// Finder-launched apps do not inherit the user's interactive shell PATH.
pub fn boat_cli() -> tokio::process::Command {
    let exe = std::env::home_dir()
        .map(|h| h.join(".local/bin/boat"))
        .into_iter()
        .chain(["/opt/homebrew/bin/boat", "/usr/local/bin/boat"].map(std::path::PathBuf::from))
        .find(|p| p.is_file())
        .unwrap_or_else(|| "boat".into());
    let mut command = tokio::process::Command::new(exe);
    command.arg("--no-update").kill_on_drop(true);
    command
}

impl RemoteShell {
    pub async fn run(&self, script: &str) -> Result<String> {
        if let Self::Compute(sandbox) = self {
            return sandbox.run(script).await;
        }
        let out = self.command(script)?.output().await?;
        anyhow::ensure!(
            out.status.success(),
            "Remote command failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(String::from_utf8(out.stdout)?)
    }

    fn command(&self, script: &str) -> Result<tokio::process::Command> {
        let mut command = match self {
            Self::Compute(_) => anyhow::bail!("ComputeSDK uses a private process stream"),
            Self::OpenSsh(args) => {
                let mut command = tokio::process::Command::new("ssh");
                command.args(args);
                command
            }
            Self::Boat(id) => {
                let mut command = boat_cli();
                command.args(["ssh", id]);
                command
            }
        };
        command
            .arg(bootstrap::shell(script))
            .stdin(Stdio::null())
            .kill_on_drop(true);
        Ok(command)
    }
}

#[derive(Clone)]
pub struct SshCommand {
    pub transport: RemoteShell,
    pub workspace: Option<String>,
    pub attach: String,
}

impl SshCommand {
    pub(crate) async fn open(&self) -> Result<Socket> {
        let image = bootstrap::prepare(&self.transport).await?;
        let mut launch = image.launch(&self.attach);
        if let Some(path) = &self.workspace {
            launch = format!("cd '{}' && {launch}", path.replace('\'', "'\\''"));
        }
        if let RemoteShell::Compute(sandbox) = &self.transport {
            return sandbox.open(&launch).await;
        }
        let mut child = self
            .transport
            .command(&launch)?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("Start remote transport")?;
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut stderr = BufReader::new(child.stderr.take().unwrap()).lines();
        let mut line = Vec::new();
        let mut last_error = String::new();
        let mut read_errors = true;
        tokio::time::timeout(Duration::from_secs(65), async {
            loop {
                tokio::select! {
                    result = stdout.read_until(b'\n', &mut line) => {
                        if result? == 0 {
                            if read_errors {
                                while let Some(error) = stderr.next_line().await? { last_error = error; }
                            }
                            anyhow::bail!("SSH connection failed: {last_error}");
                        }
                        if line.strip_suffix(b"\n") == Some(GREETING.as_bytes()) { return Ok(()); }
                        line.clear();
                    }
                    result = stderr.next_line(), if read_errors => match result? {
                        Some(error) => last_error = error,
                        None => read_errors = false,
                    }
                }
            }
        }).await.context("Timed out waiting for the remote Roder daemon")??;
        let stdin = child.stdin.take().unwrap();
        let (inside, mut outside) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let mut pipes = tokio::io::join(stdout, stdin);
            tokio::select! {
                _ = tokio::io::copy_bidirectional(&mut outside, &mut pipes) => {}
                _ = child.wait() => {}
                _ = async { while let Ok(Some(_)) = stderr.next_line().await {} std::future::pending::<()>().await } => {}
            }
        });
        Ok(WebSocketStream::from_raw_socket(
            Box::new(inside) as Box<dyn SocketIo>,
            Role::Client,
            None,
        )
        .await)
    }
}

/// Relay one SSH login to an already authenticated persistent workspace client.
pub async fn serve(client: RemoteAppClient, info: Value) -> Result<()> {
    let mut stdout = tokio::io::stdout();
    stdout.write_all(format!("{GREETING}\n").as_bytes()).await?;
    stdout.flush().await?;
    let stream = WebSocketStream::from_raw_socket(
        tokio::io::join(tokio::io::stdin(), stdout),
        Role::Server,
        None,
    )
    .await;
    let (mut writer, mut reader) = stream.split();
    let mut notifications = client.subscribe_notifications();
    let mut events = client.subscribe_events();
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Message>(32);
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(async move {
        while let Some(message) = rx.recv().await {
            send_message(&mut writer, message).await?;
        }
        writer.close().await?;
        anyhow::Ok(())
    });
    let replies = tx.clone();
    tasks.spawn(async move {
        while let Some(message) = reader.next().await {
            let Message::Text(text) = message? else {
                continue;
            };
            let request: roder_protocol::JsonRpcRequest = serde_json::from_str(&text)?;
            let value = if request.method == "desktop/sshInfo" {
                json!({"jsonrpc":"2.0","id":request.id,"result":info})
            } else {
                serde_json::to_value(client.request(request).await)?
            };
            replies
                .send(Message::text(serde_json::to_string(&value)?))
                .await?;
        }
        anyhow::Ok(())
    });
    loop {
        let value = tokio::select! {
            n = notifications.recv() => match n {
                Ok(n) => serde_json::to_value(n)?,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            },
            e = events.recv() => match e {
                Ok(e) => json!({"jsonrpc":"2.0","method":NODE_EVENT_METHOD,"params":e}),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            },
            _ = tasks.join_next() => break,
        };
        if tx
            .send(Message::text(serde_json::to_string(&value)?))
            .await
            .is_err()
        {
            break;
        }
    }
    Ok(())
}
