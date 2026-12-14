//! ComputeSDK supplies a private stdin pipe and a UTF-8 SSE stream. Only the
//! bootstrap uses commands. The attached process carries the Flash RPC socket.
use super::{GREETING, Socket, SocketIo, bootstrap};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};

#[derive(Clone)]
pub struct Compute {
    base: String,
    key: fn() -> Option<String>,
    http: Client,
}

impl Compute {
    pub fn new(id: &str, key: fn() -> Option<String>) -> Result<Self> {
        ensure!(
            id.len() == 36
                && id
                    .bytes()
                    .enumerate()
                    .all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit()
                    }),
            "Invalid ComputeSDK sandbox ID"
        );
        Ok(Self {
            base: format!("https://platform.computesdk.com/api/v1/sandboxes/{id}"),
            key,
            http: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(15))
                .build()?,
        })
    }

    fn auth(&self, request: RequestBuilder) -> Result<RequestBuilder> {
        Ok(
            request
                .bearer_auth((self.key)().context("Configure your ComputeSDK API key in Flash")?),
        )
    }

    async fn post(&self, path: &str, data: Value) -> Result<Value> {
        let response = self
            .auth(self.http.post(format!("{}{path}", self.base)))?
            .timeout(Duration::from_secs(180))
            .header("Accept", "application/json")
            .json(&data)
            .send()
            .await?;
        ensure!(
            response.status().is_success(),
            "ComputeSDK {path} returned {}",
            response.status()
        );
        Ok(response.json().await?)
    }

    pub(super) async fn run(&self, script: &str) -> Result<String> {
        let result = self
            .post(
                "/commands",
                json!({"command":bootstrap::shell(script),"timeoutMs":120000}),
            )
            .await?;
        ensure!(
            result["exitCode"] == 0,
            "Sandbox setup failed: {}",
            result["stderr"].as_str().unwrap_or("").trim()
        );
        Ok(result["stdout"]
            .as_str()
            .context("Missing sandbox output")?
            .to_owned())
    }

    pub(super) async fn install(&self, path: &Path, script: &str) -> Result<()> {
        let path = path.to_owned();
        let data = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
            let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            let mut archive = tar::Builder::new(gzip);
            archive.append_path_with_name(path, "payload")?;
            Ok(archive.into_inner()?.finish()?)
        })
        .await??;
        let dir = format!("/tmp/roder-flash-{:032x}", rand::random::<u128>());
        let transfer = self
            .post("/transfers", json!({"direction":"upload","path":dir}))
            .await?;
        let url = transfer["uploadUrl"]
            .as_str()
            .context("Missing ComputeSDK upload URL")?;
        ensure!(url.starts_with("https://"), "Expected HTTPS upload URL");
        let id = transfer["transferId"]
            .as_str()
            .context("Missing ComputeSDK transfer ID")?;
        // Never send the organization credential to storage or include signed URLs in errors.
        let response = self
            .http
            .put(url)
            .timeout(Duration::from_secs(300))
            .header("Content-Type", "application/gzip")
            .body(data)
            .send()
            .await
            .map_err(reqwest::Error::without_url)?;
        ensure!(
            response.status().is_success(),
            "Flash upload returned {}",
            response.status()
        );
        self.post(&format!("/transfers/{id}/complete"), json!({}))
            .await?;
        self.run(&format!(
            "trap 'rm -f {dir}/payload; rmdir {dir}' EXIT\n{} < {dir}/payload",
            bootstrap::shell(script)
        ))
        .await?;
        Ok(())
    }

    pub(super) async fn open(&self, launch: &str) -> Result<Socket> {
        // stdout is text-only. Unbuffered reads preserve arbitrary WebSocket
        // frame boundaries. stdin goes directly to Roder via binary writes.
        let bridge = r#"import base64,os,subprocess,sys
p=subprocess.Popen(["sh","-c",sys.argv[1]],stdout=subprocess.PIPE)
while block:=os.read(p.stdout.fileno(),16384):
 print(base64.b64encode(block).decode(),flush=True)
sys.exit(p.wait())"#;
        let quote = |s: &str| format!("'{}'", s.replace('\'', "'\"'\"'"));
        let command = format!("exec python3 -u -c {} {}", quote(bridge), quote(launch));
        let result = self
            .post("/processes", json!({"command":command,"stdin":true}))
            .await?;
        let job = result["process"]["jobId"]
            .as_str()
            .context("Missing sandbox job ID")?;
        let path = format!("/processes/{job}");
        let (local, remote) = tokio::io::duplex(128 * 1024);
        let sandbox = self.clone();
        let (failure, reason) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let result = sandbox.pump(&path, remote).await;
            let _ = failure.send(result);
            let _ = sandbox
                .post(&format!("{path}/kill"), json!({"signal":"SIGTERM"}))
                .await;
        });
        let (read, write) = tokio::io::split(local);
        let mut read = BufReader::new(read);
        let mut greeting = String::new();
        tokio::time::timeout(Duration::from_secs(70), read.read_line(&mut greeting))
            .await
            .context("Timed out starting Roder in ComputeSDK")??;
        if greeting.is_empty() {
            reason.await??;
        }
        ensure!(
            greeting.trim_end() == GREETING,
            "Missing remote Roder greeting"
        );
        Ok(WebSocketStream::from_raw_socket(
            Box::new(tokio::io::join(read, write)) as Box<dyn SocketIo>,
            Role::Client,
            None,
        )
        .await)
    }

    async fn pump(&self, path: &str, stream: DuplexStream) -> Result<()> {
        let (mut input, mut output) = tokio::io::split(stream);
        let write = async {
            let mut bytes = [0; 32768];
            loop {
                let n = input.read(&mut bytes).await?;
                if n == 0 {
                    return Ok(());
                }
                self.post(
                    &format!("{path}/stdin"),
                    json!({"data":STANDARD.encode(&bytes[..n]),"encoding":"base64"}),
                )
                .await?;
            }
        };
        let read = async {
            let mut response = self
                .auth(self.http.get(format!("{}{path}", self.base)))?
                .header("Accept", "text/event-stream")
                .send()
                .await?
                .error_for_status()?;
            let mut events = Events::default();
            while let Some(bytes) = response.chunk().await? {
                output.write_all(&events.feed(&bytes)?).await?;
            }
            anyhow::bail!("ComputeSDK stream ended")
        };
        tokio::select! {result=write=>result,result=read=>result}
    }
}

#[derive(Default)]
struct Events {
    line: Vec<u8>,
    event: String,
    encoded: String,
    stderr: String,
}
impl Events {
    fn feed(&mut self, chunk: &[u8]) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        for piece in chunk.split_inclusive(|b| *b == b'\n') {
            self.line.extend_from_slice(piece);
            ensure!(
                self.line.len() < 8 * 1024 * 1024,
                "Oversized ComputeSDK event"
            );
            if !piece.ends_with(b"\n") {
                continue;
            }
            let line = std::str::from_utf8(&self.line)?.trim();
            if let Some(event) = line.strip_prefix("event:") {
                self.event = event.trim().into();
            }
            if let Some(data) = line.strip_prefix("data:") {
                let value: Value = serde_json::from_str(data)?;
                let text = value["chunk"].as_str().unwrap_or("");
                match self.event.as_str() {
                    "stdout" => {
                        self.encoded.push_str(text);
                        while let Some(end) = self.encoded.find('\n') {
                            STANDARD.decode_vec(self.encoded[..end].trim(), &mut output)?;
                            self.encoded.drain(..=end);
                        }
                        ensure!(self.encoded.len() < 32768, "Malformed ComputeSDK stdout");
                    }
                    "stderr" => self.stderr = text.chars().take(500).collect(),
                    "exit" | "error" => anyhow::bail!("Remote Roder stopped: {}", self.stderr),
                    _ => {}
                }
            }
            self.line.clear();
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_events_preserve_binary_frames() {
        let mut events = Events::default();
        let data=b"event: stdout\r\ndata: {\"chunk\":\"AA\"}\r\n\r\nevent: stdout\ndata: {\"chunk\":\"H/\\nAg==\\n\"}\n\n";
        let out: Vec<_> = data
            .chunks(3)
            .flat_map(|bytes| events.feed(bytes).unwrap())
            .collect();
        assert_eq!(out, [0, 1, 255, 2]);
    }
}
