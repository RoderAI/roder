use anyhow::Context;
use roder_api::remote_runner::{
    RemoteRunnerSession, RunnerArtifactExportRequest, RunnerArtifactExportResult, RunnerCommandId,
    RunnerCommandRequest, RunnerCommandResult, RunnerDestination, RunnerFileReadRequest,
    RunnerFileReadResult, RunnerFileWriteRequest, RunnerPortRequest, RunnerPortResult,
    RunnerSessionState, RunnerSnapshotRef,
};
use serde::Deserialize;

use crate::HostedRunnerSpec;
use crate::config::normalize_base_url;
use crate::response::{decode_bytes, decode_empty, decode_response};

#[derive(Debug, Clone)]
pub(crate) struct HostedRunnerConfig {
    pub(crate) token: String,
    pub(crate) base_url: String,
}

impl HostedRunnerConfig {
    pub(crate) fn from_destination(
        spec: &HostedRunnerSpec,
        destination: &RunnerDestination,
    ) -> anyhow::Result<Self> {
        let token = destination
            .config
            .get("token")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .or_else(|| std::env::var(spec.token_env).ok())
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "{} runner requires {} or destination config token",
                    spec.provider_id,
                    spec.token_env
                )
            })?;
        let base_url = destination
            .config
            .get("base_url")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .or_else(|| std::env::var(spec.base_url_env).ok())
            .unwrap_or_else(|| spec.default_base_url.to_string());
        Ok(Self {
            token,
            base_url: normalize_base_url(&base_url),
        })
    }

    pub(crate) fn from_state(
        spec: &HostedRunnerSpec,
        state: &RunnerSessionState,
    ) -> anyhow::Result<Self> {
        let token = std::env::var(spec.token_env).map_err(|_| {
            anyhow::anyhow!(
                "{} runner resume requires {}",
                spec.provider_id,
                spec.token_env
            )
        })?;
        let base_url = state
            .metadata
            .get("base_url")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .or_else(|| std::env::var(spec.base_url_env).ok())
            .unwrap_or_else(|| spec.default_base_url.to_string());
        Ok(Self {
            token,
            base_url: normalize_base_url(&base_url),
        })
    }
}

#[derive(Debug)]
pub(crate) struct HostedRunnerSession {
    pub(crate) spec: HostedRunnerSpec,
    pub(crate) client: reqwest::Client,
    pub(crate) state: RunnerSessionState,
    pub(crate) token: String,
    pub(crate) base_url: String,
}

#[async_trait::async_trait]
impl RemoteRunnerSession for HostedRunnerSession {
    fn state(&self) -> RunnerSessionState {
        self.state.clone()
    }

    async fn run_command(
        &self,
        request: RunnerCommandRequest,
    ) -> anyhow::Result<RunnerCommandResult> {
        let response = self
            .client
            .post(format!(
                "{}/sessions/{}/commands",
                self.base_url, self.state.session_id
            ))
            .bearer_auth(&self.token)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&request)?)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("run {} runner command", self.spec.provider_id))?;
        decode_response(response, "run command").await
    }

    async fn cancel_command(&self, command_id: &RunnerCommandId) -> anyhow::Result<bool> {
        let response = self
            .client
            .delete(format!(
                "{}/sessions/{}/commands/{}",
                self.base_url, self.state.session_id, command_id
            ))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("cancel {} runner command", self.spec.provider_id))?;
        let result: CancelCommandResponse = decode_response(response, "cancel command").await?;
        Ok(result.cancelled)
    }

    async fn read_file(
        &self,
        request: RunnerFileReadRequest,
    ) -> anyhow::Result<RunnerFileReadResult> {
        let response = self
            .client
            .get(format!(
                "{}/sessions/{}/files?path={}",
                self.base_url,
                self.state.session_id,
                urlencoding::encode(&request.path.to_string_lossy())
            ))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("read {} runner file", self.spec.provider_id))?;
        let bytes = decode_bytes(response, "read file").await?;
        Ok(RunnerFileReadResult {
            path: request.path,
            contents: bytes,
        })
    }

    async fn write_file(&self, request: RunnerFileWriteRequest) -> anyhow::Result<()> {
        let response = self
            .client
            .put(format!(
                "{}/sessions/{}/files?path={}",
                self.base_url,
                self.state.session_id,
                urlencoding::encode(&request.path.to_string_lossy())
            ))
            .bearer_auth(&self.token)
            .body(request.contents)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("write {} runner file", self.spec.provider_id))?;
        decode_empty(response, "write file").await
    }

    async fn expose_port(&self, request: RunnerPortRequest) -> anyhow::Result<RunnerPortResult> {
        let response = self
            .client
            .post(format!(
                "{}/sessions/{}/ports",
                self.base_url, self.state.session_id
            ))
            .bearer_auth(&self.token)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&request)?)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("expose {} runner port", self.spec.provider_id))?;
        decode_response(response, "expose port").await
    }

    async fn export_artifact(
        &self,
        request: RunnerArtifactExportRequest,
    ) -> anyhow::Result<RunnerArtifactExportResult> {
        let response = self
            .client
            .post(format!(
                "{}/sessions/{}/artifacts",
                self.base_url, self.state.session_id
            ))
            .bearer_auth(&self.token)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&request)?)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("export {} runner artifact", self.spec.provider_id))?;
        decode_response(response, "export artifact").await
    }

    async fn snapshot(&self) -> anyhow::Result<Option<RunnerSnapshotRef>> {
        let response = self
            .client
            .post(format!(
                "{}/sessions/{}/snapshots",
                self.base_url, self.state.session_id
            ))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("snapshot {} runner", self.spec.provider_id))?;
        let result: SnapshotResponse = decode_response(response, "snapshot").await?;
        Ok(result.snapshot)
    }

    async fn close(&self) -> anyhow::Result<()> {
        let response = self
            .client
            .delete(format!(
                "{}/sessions/{}",
                self.base_url, self.state.session_id
            ))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("delete {} runner session", self.spec.provider_id))?;
        decode_empty(response, "delete session").await
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateSessionResponse {
    pub(crate) session_id: String,
    #[serde(default)]
    pub(crate) snapshot: Option<RunnerSnapshotRef>,
}

#[derive(Debug, Deserialize)]
struct CancelCommandResponse {
    cancelled: bool,
}

#[derive(Debug, Deserialize)]
struct SnapshotResponse {
    #[serde(default)]
    snapshot: Option<RunnerSnapshotRef>,
}
