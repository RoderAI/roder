use anyhow::{Context, bail};
use roder_api::remote_runner::{
    RunnerArtifactExportRequest, RunnerArtifactExportResult, RunnerCommandRequest,
    RunnerCommandResult, RunnerFileReadRequest, RunnerPortRequest, RunnerPortResult,
};
use roder_ext_runner_hosted_common::config::encode_query_pairs;
use roder_ext_runner_hosted_common::redact::redact_text;
use roder_ext_runner_hosted_common::response::json_error_message;
use serde::{Deserialize, Serialize};

use crate::config::{PROVIDER_ID, SpritesConfig};
use crate::exec_ws::decode_non_tty_stream;
use crate::filesystem::normalize_workspace_path;

mod app_server;
mod manifest;

pub use app_server::{SpriteService, SpriteServiceState, SpritesAppServerDeployment};

#[derive(Debug, Clone)]
pub struct SpritesClient {
    pub(crate) http: reqwest::Client,
    pub config: SpritesConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Sprite {
    pub name: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct SpritesCommandResponse {
    #[serde(default)]
    pub id: Option<serde_json::Value>,
    #[serde(default)]
    pub session_id: Option<serde_json::Value>,
    #[serde(default)]
    pub command_id: Option<String>,
    #[serde(default, alias = "code")]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
}

#[derive(Debug, Clone)]
pub struct SpritesHttpError {
    pub operation: String,
    pub status: reqwest::StatusCode,
    pub body: String,
}

impl std::fmt::Display for SpritesHttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} failed with {}: {}",
            self.operation, self.status, self.body
        )
    }
}

impl std::error::Error for SpritesHttpError {}

impl SpritesClient {
    pub fn new(http: reqwest::Client, config: SpritesConfig) -> Self {
        Self { http, config }
    }

    pub async fn ensure_sprite(&self) -> anyhow::Result<Sprite> {
        if let Some(name) = &self.config.sprite_name {
            match self.get_sprite(name).await {
                Ok(sprite) => return Ok(sprite),
                Err(error) => {
                    if !error.to_string().contains("404") {
                        return Err(error);
                    }
                }
            }
            return self.create_sprite(name).await;
        }
        let name = self.config.generated_sprite_name();
        self.create_sprite(&name).await
    }

    pub async fn create_sprite(&self, name: &str) -> anyhow::Result<Sprite> {
        let mut body = serde_json::json!({
            "name": name,
            "url_settings": {"auth": self.config.url_auth.as_str()},
        });
        if !self.config.labels.is_empty() {
            body["labels"] = serde_json::json!(self.config.labels);
        }
        if !self.config.metadata.is_null() {
            body["metadata"] = self.config.metadata.clone();
        }
        let response = self
            .http
            .post(self.url("/v1/sprites"))
            .bearer_auth(&self.config.token)
            .json(&body)
            .send()
            .await
            .context("create sprites runner sprite")?;
        self.decode_json(response, "create sprite").await
    }

    pub async fn get_sprite(&self, name: &str) -> anyhow::Result<Sprite> {
        let response = self
            .http
            .get(self.sprite_url(name, ""))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("get sprites runner sprite")?;
        self.decode_json(response, "get sprite").await
    }

    pub async fn delete_sprite(&self, name: &str) -> anyhow::Result<()> {
        let response = self
            .http
            .delete(self.sprite_url(name, ""))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("delete sprites runner sprite")?;
        self.decode_empty(response, "delete sprite").await
    }

    pub async fn ensure_working_dir(&self, sprite_name: &str) -> anyhow::Result<()> {
        self.write_file_bytes(sprite_name, ".roder-runner-ready", Vec::new())
            .await
    }

    pub async fn run_command(
        &self,
        sprite_name: &str,
        request: RunnerCommandRequest,
    ) -> anyhow::Result<RunnerCommandResult> {
        let cwd = request
            .cwd
            .as_ref()
            .map(|path| normalize_workspace_path(path))
            .transpose()?
            .map(|path| format!("{}/{}", self.config.working_dir, path))
            .unwrap_or_else(|| self.config.working_dir.clone());
        let response = self
            .http
            .post(self.exec_url(sprite_name, &request, &cwd))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("run sprites runner command")?;
        let command = self.decode_command_response(response).await?;
        Ok(RunnerCommandResult {
            command_id: request.command_id,
            exit_code: command.exit_code,
            stdout: command.stdout,
            stderr: command.stderr,
        })
    }

    pub async fn cancel_command(
        &self,
        sprite_name: &str,
        command_id: &str,
    ) -> anyhow::Result<bool> {
        let response = self
            .http
            .post(self.sprite_url(
                sprite_name,
                &format!("/exec/{}/kill", urlencoding::encode(command_id)),
            ))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("cancel sprites runner command")?;
        self.decode_ndjson_for_errors(response, "cancel command")
            .await?;
        Ok(true)
    }

    pub async fn expose_port(
        &self,
        sprite: &Sprite,
        request: RunnerPortRequest,
    ) -> anyhow::Result<RunnerPortResult> {
        Ok(RunnerPortResult {
            port: request.port,
            url: sprite.url.as_ref().map(|url| {
                if self.config.url_auth.as_str() == "public" {
                    url.clone()
                } else {
                    format!("{url}#port-{}", request.port)
                }
            }),
        })
    }

    pub async fn export_artifact(
        &self,
        sprite_name: &str,
        request: RunnerArtifactExportRequest,
    ) -> anyhow::Result<RunnerArtifactExportResult> {
        if request.recursive {
            bail!("sprites runner artifact export currently supports files only");
        }
        let read = self
            .read_file(
                sprite_name,
                RunnerFileReadRequest {
                    path: request.path.clone(),
                },
            )
            .await?;
        Ok(RunnerArtifactExportResult {
            path: request.path,
            artifact_id: format!("sprites-inline-{}", read.contents.len()),
            url: None,
            metadata: serde_json::json!({
                "provider": PROVIDER_ID,
                "size": read.contents.len(),
                "inline": true
            }),
        })
    }

    pub async fn put_policy(
        &self,
        sprite_name: &str,
        path: &str,
        value: &serde_json::Value,
    ) -> anyhow::Result<()> {
        let response = self
            .http
            .put(self.sprite_url(sprite_name, path))
            .bearer_auth(&self.config.token)
            .json(value)
            .send()
            .await
            .with_context(|| format!("apply sprites policy {path}"))?;
        self.decode_empty(response, "apply policy").await
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.config.base_url, path)
    }

    pub(crate) fn sprite_url(&self, sprite_name: &str, path: &str) -> String {
        format!(
            "{}/v1/sprites/{}{}",
            self.config.base_url,
            urlencoding::encode(sprite_name),
            path
        )
    }

    fn exec_url(&self, sprite_name: &str, request: &RunnerCommandRequest, cwd: &str) -> String {
        let mut pairs = vec![
            ("path", request.program.clone()),
            ("dir", cwd.to_string()),
            ("cmd", request.program.clone()),
        ];
        for arg in &request.args {
            pairs.push(("cmd", arg.clone()));
        }
        for (key, value) in &request.env {
            pairs.push(("env", format!("{key}={value}")));
        }
        format!(
            "{}?{}",
            self.sprite_url(sprite_name, "/exec"),
            encode_query_pairs(&pairs)
        )
    }

    pub(crate) fn http_error(
        &self,
        operation: &str,
        status: reqwest::StatusCode,
        body: &[u8],
    ) -> anyhow::Error {
        SpritesHttpError {
            operation: operation.to_string(),
            status,
            body: redact_text(&String::from_utf8_lossy(body), &self.config.token),
        }
        .into()
    }

    async fn read_checked_bytes(
        &self,
        response: reqwest::Response,
        operation: &str,
    ) -> anyhow::Result<Vec<u8>> {
        let status = response.status();
        let body = response.bytes().await?;
        if !status.is_success() {
            return Err(self.http_error(operation, status, &body));
        }
        Ok(body.to_vec())
    }

    pub(crate) async fn decode_json<T: for<'de> Deserialize<'de>>(
        &self,
        response: reqwest::Response,
        operation: &str,
    ) -> anyhow::Result<T> {
        let body = self.read_checked_bytes(response, operation).await?;
        serde_json::from_slice(&body)
            .with_context(|| format!("decode sprites {operation} response"))
    }

    async fn decode_command_response(
        &self,
        response: reqwest::Response,
    ) -> anyhow::Result<SpritesCommandResponse> {
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = self.read_checked_bytes(response, "run command").await?;
        if content_type.starts_with("application/json") {
            return serde_json::from_slice(&body)
                .with_context(|| "decode sprites run command response");
        }
        let output = decode_non_tty_stream(&body);
        Ok(SpritesCommandResponse {
            id: None,
            session_id: None,
            command_id: None,
            exit_code: output.exit_code,
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    pub(crate) async fn decode_bytes(
        &self,
        response: reqwest::Response,
        operation: &str,
    ) -> anyhow::Result<Vec<u8>> {
        self.read_checked_bytes(response, operation).await
    }

    pub(crate) async fn decode_empty(
        &self,
        response: reqwest::Response,
        operation: &str,
    ) -> anyhow::Result<()> {
        let _ = self.read_checked_bytes(response, operation).await?;
        Ok(())
    }

    pub(crate) async fn decode_ndjson_for_errors(
        &self,
        response: reqwest::Response,
        operation: &str,
    ) -> anyhow::Result<String> {
        let body = self.read_checked_bytes(response, operation).await?;
        let text = String::from_utf8_lossy(&body).to_string();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(line)
                && value.get("type").and_then(serde_json::Value::as_str) == Some("error")
            {
                bail!(
                    "{} failed: {}",
                    operation,
                    redact_text(
                        json_error_message(&value).unwrap_or("unknown sprites error"),
                        &self.config.token
                    )
                );
            }
        }
        Ok(text)
    }
}
