use std::sync::Arc;

use anyhow::Context;
use roder_api::remote_runner::{
    RemoteRunnerProvider, RemoteRunnerProviderId, RemoteRunnerSession, RunnerCapabilities,
    RunnerDestination, RunnerMountCapabilities, RunnerSessionState,
};

pub mod config;
pub mod redact;
pub mod response;
mod session;
pub mod testing;
pub mod validation;

use redact::redact_json;
use response::decode_response;
use session::{CreateSessionResponse, HostedRunnerConfig, HostedRunnerSession};
pub use testing::{run_live_smoke_if_enabled, run_mock_lifecycle_test};
use validation::validate_mounts;

#[derive(Debug, Clone)]
pub struct HostedRunnerSpec {
    pub provider_id: &'static str,
    pub token_env: &'static str,
    pub base_url_env: &'static str,
    pub default_base_url: &'static str,
    pub live_env: &'static str,
}

impl HostedRunnerSpec {
    pub fn capabilities(&self) -> RunnerCapabilities {
        RunnerCapabilities {
            command_exec: true,
            file_read: true,
            file_write: true,
            port_preview: true,
            snapshots: true,
            cancellation: true,
            artifact_export: true,
            mounts: RunnerMountCapabilities {
                s3: true,
                gcs: true,
                r2: true,
                azure_blob: true,
                box_storage: true,
                provider_native: true,
            },
            pausable: false,
            detachable: false,
        }
    }
}

#[derive(Debug)]
pub struct HostedRunnerProvider {
    spec: HostedRunnerSpec,
    client: reqwest::Client,
}

impl HostedRunnerProvider {
    pub fn new(spec: HostedRunnerSpec) -> Self {
        Self {
            spec,
            client: reqwest::Client::new(),
        }
    }
}

#[async_trait::async_trait]
impl RemoteRunnerProvider for HostedRunnerProvider {
    fn id(&self) -> RemoteRunnerProviderId {
        self.spec.provider_id.to_string()
    }

    fn capabilities(&self) -> RunnerCapabilities {
        self.spec.capabilities()
    }

    async fn create_session(
        &self,
        destination: RunnerDestination,
    ) -> anyhow::Result<Arc<dyn RemoteRunnerSession>> {
        let config = HostedRunnerConfig::from_destination(&self.spec, &destination)?;
        let payload = serde_json::json!({
            "destination_id": destination.id,
            "provider_id": self.spec.provider_id,
            "manifest": destination.default_manifest,
            "config": redact_json(&destination.config),
        });
        let response = self
            .client
            .post(format!("{}/sessions", config.base_url))
            .bearer_auth(&config.token)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&payload)?)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("create {} runner session", self.spec.provider_id))?;
        let created: CreateSessionResponse = decode_response(response, "create session").await?;
        let state = RunnerSessionState {
            provider_id: self.spec.provider_id.to_string(),
            session_id: created.session_id,
            destination_id: destination.id,
            snapshot: created.snapshot,
            metadata: serde_json::json!({
                "base_url": config.base_url,
                "provider": self.spec.provider_id,
            }),
        };
        Ok(Arc::new(HostedRunnerSession {
            spec: self.spec.clone(),
            client: self.client.clone(),
            state,
            token: config.token,
            base_url: config.base_url,
        }))
    }

    async fn validate_destination(&self, destination: &RunnerDestination) -> anyhow::Result<()> {
        let _ = HostedRunnerConfig::from_destination(&self.spec, destination)?;
        validate_mounts(
            self.spec.provider_id,
            &destination.default_manifest.mounts,
            &self.spec.capabilities().mounts,
        )
    }

    async fn resume_session(
        &self,
        state: RunnerSessionState,
    ) -> anyhow::Result<Arc<dyn RemoteRunnerSession>> {
        let config = HostedRunnerConfig::from_state(&self.spec, &state)?;
        let response = self
            .client
            .get(format!("{}/sessions/{}", config.base_url, state.session_id))
            .bearer_auth(&config.token)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("resume {} runner session", self.spec.provider_id))?;
        let _: serde_json::Value = decode_response(response, "resume session").await?;
        Ok(Arc::new(HostedRunnerSession {
            spec: self.spec.clone(),
            client: self.client.clone(),
            state,
            token: config.token,
            base_url: config.base_url,
        }))
    }
}
