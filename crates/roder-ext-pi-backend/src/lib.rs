//! Pi's JSONL RPC agent runtime.

mod automation;
mod branch;
mod dialog;
mod events;
mod export;
mod queue;
mod rpc;
mod session;
mod session_entries;
mod storage;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, ensure};
use async_trait::async_trait;
use roder_api::backend::{
    AgentBackend, AgentBackendSession, BackendBranch, BackendModel, BackendStart,
    BackendThreadSummary,
};
use roder_api::capabilities::CapabilityRequest;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};
use roder_api::policy_mode::PolicyMode;
use serde_json::{Value, json};

use crate::rpc::{Mode, Rpc};
use crate::session::Session;

pub const ID: &str = "pi";
pub const EXTENSION_ID: &str = "roder-ext-pi-backend";
pub const CAPABILITY: &str = "process.pi";

pub struct PiBackendExtension;

impl RoderExtension for PiBackendExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: EXTENSION_ID.into(),
            name: "Pi Agent Backend".into(),
            version: semver::Version::parse(env!("CARGO_PKG_VERSION"))
                .expect("Cargo package version is valid semver"),
            api_version: "0.1.0".into(),
            description: Some("Pi coding agent via JSONL RPC".into()),
            provides: vec![ProvidedService::AgentBackend(ID.into())],
            required_capabilities: vec![CapabilityRequest::new(CAPABILITY)],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.agent_backend(Arc::new(PiBackend::default()));
        Ok(())
    }
}

pub struct PiBackend {
    program: PathBuf,
}

impl Default for PiBackend {
    fn default() -> Self {
        Self::with_program("pi")
    }
}

impl PiBackend {
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
        }
    }
}

#[async_trait]
impl AgentBackend for PiBackend {
    fn id(&self) -> &'static str {
        ID
    }

    fn supports_thread_lifecycle(&self) -> bool {
        true
    }

    async fn connect(
        &self,
        mut start: BackendStart,
    ) -> anyhow::Result<Box<dyn AgentBackendSession>> {
        let saved = if let Some(id) = start.resume_thread.as_deref() {
            let saved = storage::find(&start.cwd, id).await?;
            start.cwd = PathBuf::from(&saved.summary.snapshot.cwd);
            ensure!(
                start.cwd.is_absolute(),
                "Pi session has no absolute workspace path"
            );
            Some(saved)
        } else {
            None
        };
        let rpc = Rpc::spawn(
            &self.program,
            &start.cwd,
            Mode::Persistent,
            saved.as_ref().map(|session| session.path.as_path()),
        )?;
        let snapshot = saved.map(|session| session.summary.snapshot);
        Ok(Box::new(Session::connect(rpc, start, snapshot).await?))
    }

    async fn connect_ephemeral(
        &self,
        start: BackendStart,
    ) -> anyhow::Result<Box<dyn AgentBackendSession>> {
        ensure!(
            start.resume_thread.is_none(),
            "an ephemeral Pi session cannot resume history"
        );
        let rpc = Rpc::spawn(&self.program, &start.cwd, Mode::Ephemeral, None)?;
        Ok(Box::new(Session::connect(rpc, start, None).await?))
    }

    async fn list_threads(
        &self,
        cwd: PathBuf,
        limit: Option<usize>,
    ) -> anyhow::Result<Vec<BackendThreadSummary>> {
        storage::list(&cwd, limit).await
    }

    async fn read_saved_thread(
        &self,
        cwd: PathBuf,
        id: &str,
    ) -> anyhow::Result<Option<BackendThreadSummary>> {
        Ok(Some(storage::find(&cwd, id).await?.summary))
    }

    async fn branch_thread(
        &self,
        cwd: PathBuf,
        thread_id: &str,
        from_turn_id: Option<&str>,
        policy_mode: PolicyMode,
    ) -> anyhow::Result<BackendBranch> {
        branch::create(&self.program, &cwd, thread_id, from_turn_id, policy_mode).await
    }

    async fn list_models(&self, cwd: PathBuf) -> anyhow::Result<Vec<BackendModel>> {
        let mut rpc = Rpc::spawn(&self.program, &cwd, Mode::Probe, None)?;
        let state = rpc.request(json!({"type": "get_state"})).await?;
        let default = model_provider_and_id(&state["model"]).ok();
        let default_reasoning = state["thinkingLevel"].as_str().unwrap_or("off");
        let active_levels = if state["model"]["reasoning"] == true {
            let data = rpc
                .request(json!({"type": "get_available_thinking_levels"}))
                .await?;
            data["levels"]
                .as_array()
                .context("Pi did not return the active model's thinking levels")?
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        } else {
            vec!["off".into()]
        };
        let models = rpc.request(json!({"type": "get_available_models"})).await?;
        let models = models["models"]
            .as_array()
            .context("Pi did not return a model list")?;
        let models = models
            .iter()
            .map(|model| {
                let (provider, id) = model_provider_and_id(model)?;
                let is_default = default
                    .as_ref()
                    .is_some_and(|(default_provider, default_id)| {
                        default_provider == &provider && default_id == &id
                    });
                let reasoning_efforts = if is_default {
                    active_levels.clone()
                } else {
                    model_thinking_levels(model)
                };
                let default_reasoning = if is_default
                    && reasoning_efforts
                        .iter()
                        .any(|level| level == default_reasoning)
                {
                    default_reasoning.into()
                } else {
                    reasoning_efforts
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "off".into())
                };
                Ok(BackendModel {
                    provider,
                    name: model["name"].as_str().unwrap_or(&id).into(),
                    context_window: model["contextWindow"]
                        .as_u64()
                        .and_then(|value| u32::try_from(value).ok())
                        .filter(|value| *value > 0),
                    id,
                    is_default,
                    default_reasoning,
                    reasoning_efforts,
                })
            })
            .collect();
        rpc.shutdown().await?;
        models
    }
}

fn model_thinking_levels(model: &Value) -> Vec<String> {
    if model["reasoning"] != true {
        return vec!["off".into()];
    }
    let levels = &model["thinkingLevelMap"];
    ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
        .into_iter()
        .filter(|level| match *level {
            "xhigh" | "max" => levels[*level].is_string(),
            _ => !levels.get(*level).is_some_and(Value::is_null),
        })
        .map(str::to_owned)
        .collect()
}

pub(crate) fn model_provider_and_id(model: &Value) -> anyhow::Result<(String, String)> {
    let provider = model["provider"]
        .as_str()
        .map(str::trim)
        .filter(|provider| !provider.is_empty())
        .context("Pi did not report a model provider")?;
    let id = model["id"]
        .as_str()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .context("Pi did not report a model ID")?;
    Ok((provider.to_owned(), id.to_owned()))
}

pub(crate) fn model_id(model: &Value) -> anyhow::Result<String> {
    let (provider, id) = model_provider_and_id(model)?;
    Ok(format!("{provider}/{id}"))
}

pub(crate) fn parse_model_spec(
    model: &str,
    fallback_provider: Option<&str>,
) -> anyhow::Result<(String, String)> {
    let trimmed = model.trim();
    ensure!(
        !trimmed.is_empty(),
        "Pi models must be specified as <provider>/<model-id> or pi/<provider>/<model-id>"
    );
    if let Some((first, rest)) = trimmed.split_once('/')
        && roder_api::normalize_backend_id(first) == ID
    {
        let (provider, id) = rest
            .split_once('/')
            .map(|(provider, id)| (provider.trim(), id.trim()))
            .filter(|(provider, id)| !provider.is_empty() && !id.is_empty())
            .context(
                "Pi models must be specified as <provider>/<model-id> or pi/<provider>/<model-id>",
            )?;
        ensure!(
            roder_api::normalize_backend_id(provider) != ID,
            "Pi model reference must not duplicate backend prefix: {trimmed:?}"
        );
        return Ok((provider.to_owned(), id.to_owned()));
    }
    if let Some((provider, id)) = trimmed.split_once('/') {
        let provider = provider.trim();
        let id = id.trim();
        ensure!(
            !provider.is_empty() && !id.is_empty(),
            "Pi models must be specified as <provider>/<model-id> or pi/<provider>/<model-id>"
        );
        if let Some((second, third)) = id.split_once('/')
            && roder_api::is_built_in_backend(provider)
            && !second.trim().is_empty()
            && !third.trim().is_empty()
            && roder_api::normalize_backend_id(provider) != ID
        {
            anyhow::bail!(
                "Pi backend cannot run model for backend {:?}",
                roder_api::normalize_backend_id(provider)
            );
        }
        return Ok((provider.to_owned(), id.to_owned()));
    }
    if let Some(provider) = fallback_provider
        .map(str::trim)
        .filter(|provider| !provider.is_empty() && *provider != "unknown")
    {
        return Ok((provider.to_owned(), trimmed.to_owned()));
    }
    anyhow::bail!(
        "Pi models must be specified as <provider>/<model-id> or pi/<provider>/<model-id>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_canonical_provider_and_raw_pi_models() {
        assert_eq!(
            parse_model_spec("pi/anthropic/claude-sonnet-4-5", None).unwrap(),
            ("anthropic".into(), "claude-sonnet-4-5".into())
        );
        assert_eq!(
            parse_model_spec("pi/example/org/alternate", None).unwrap(),
            ("example".into(), "org/alternate".into())
        );
        assert_eq!(
            parse_model_spec("example/org/alternate", None).unwrap(),
            ("example".into(), "org/alternate".into())
        );
        assert_eq!(
            parse_model_spec("claude-sonnet-4-5", Some("anthropic")).unwrap(),
            ("anthropic".into(), "claude-sonnet-4-5".into())
        );
        assert!(parse_model_spec("pi/pi/claude-sonnet-4-5", None).is_err());
        assert!(parse_model_spec("codex/openai/gpt-6.2-sol", None).is_err());
        assert!(parse_model_spec("claude-sonnet-4-5", None).is_err());
    }
}
