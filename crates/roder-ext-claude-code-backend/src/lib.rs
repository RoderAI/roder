mod hooks;
mod pane;
mod session;
mod store;

use std::path::PathBuf;
use std::sync::Arc;

use roder_api::backend::{
    AgentBackend, AgentBackendSession, BackendModel, BackendStart, BackendThreadSummary,
};
use roder_api::capabilities::CapabilityRequest;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};
use semver::Version;
use uuid::Uuid;

use crate::session::Session;
use crate::store::{Record, Store};

pub const ID: &str = "claude-code";
pub const EXTENSION_ID: &str = "roder-ext-claude-code-backend";

pub struct ClaudeCodeBackendExtension {
    pub state_dir: PathBuf,
}

impl RoderExtension for ClaudeCodeBackendExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: EXTENSION_ID.into(),
            name: "Claude Code Agent Backend".into(),
            version: Version::new(0, 1, 0),
            api_version: "0.1.0".into(),
            description: Some("Interactive Claude Code in a private PTY".into()),
            provides: vec![ProvidedService::AgentBackend(ID.into())],
            required_capabilities: vec![CapabilityRequest::new("process.claude-code-terminal")],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.agent_backend(Arc::new(ClaudeCodeBackend {
            store: Arc::new(Store::new(self.state_dir.clone())),
            cli_path: std::env::var_os("RODER_CLAUDE_CODE_CLI_PATH").map(PathBuf::from),
        }));
        Ok(())
    }
}

struct ClaudeCodeBackend {
    store: Arc<Store>,
    cli_path: Option<PathBuf>,
}

#[async_trait::async_trait]
impl AgentBackend for ClaudeCodeBackend {
    fn id(&self) -> &'static str {
        ID
    }

    fn has_terminal(&self) -> bool {
        true
    }

    async fn connect(&self, start: BackendStart) -> anyhow::Result<Box<dyn AgentBackendSession>> {
        let (record, lock) = match start.resume_thread {
            Some(id) => {
                let id = Uuid::parse_str(&id)?;
                // Check existence before creating a lock for an arbitrary ID.
                self.store.read(id)?;
                let lock = self.store.lock(id)?;
                (self.store.read(id)?, lock)
            }
            None => {
                let model = match start
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|model| !model.is_empty())
                {
                    Some(raw) => normalize_claude_model_id(raw)?,
                    None => "sonnet".into(),
                };
                let record = Record::new(start.cwd.canonicalize()?, model);
                let lock = self.store.lock(record.id)?;
                (record, lock)
            }
        };
        anyhow::ensure!(!record.archived, "Claude Code thread is archived");
        let cli = pane::executable(self.cli_path.as_deref().map(std::path::Path::as_os_str))?;
        Ok(Box::new(Session::start(
            self.store.clone(),
            record,
            lock,
            &cli,
            start.policy_mode,
        )?))
    }

    async fn list_threads(
        &self,
        _cwd: PathBuf,
        limit: Option<usize>,
    ) -> anyhow::Result<Vec<BackendThreadSummary>> {
        self.store.list(limit)
    }

    async fn list_models(&self, _cwd: PathBuf) -> anyhow::Result<Vec<BackendModel>> {
        Ok([
            ("sonnet", "Claude Sonnet"),
            ("opus", "Claude Opus"),
            ("haiku", "Claude Haiku"),
        ]
        .into_iter()
        .map(|(id, name)| BackendModel {
            provider: "anthropic".into(),
            id: id.into(),
            context_window: None,
            name: name.into(),
            is_default: id == "sonnet",
            default_reasoning: "medium".into(),
            reasoning_efforts: vec![],
        })
        .collect())
    }
}

pub(crate) fn normalize_claude_model_id(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if let Ok(model_ref) = roder_api::ModelRef::parse(trimmed)
        && roder_api::is_built_in_backend(&model_ref.backend)
    {
        anyhow::ensure!(
            model_ref.backend == roder_api::BACKEND_CLAUDE_CODE,
            "Claude Code backend cannot run model for backend {:?}",
            model_ref.backend
        );
        return Ok(model_ref.model_id);
    }
    if let Some((provider, id)) = trimmed.split_once('/')
        && !provider.trim().is_empty()
        && !id.trim().is_empty()
    {
        return Ok(id.trim().to_owned());
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lists_anthropic_models_with_canonical_model_refs() {
        let dir = tempfile::tempdir().unwrap();
        let backend = ClaudeCodeBackend {
            store: Arc::new(Store::new(dir.path().to_path_buf())),
            cli_path: None,
        };
        let models = backend.list_models(dir.path().to_path_buf()).await.unwrap();
        assert_eq!(models.len(), 3);
        assert_eq!(models[0].provider, "anthropic");
        assert_eq!(models[0].id, "sonnet");
        assert_eq!(
            models[0].model_ref(ID).to_string(),
            "claude-code/anthropic/sonnet"
        );
        assert_eq!(
            models[1].model_ref(ID).to_string(),
            "claude-code/anthropic/opus"
        );
        assert_eq!(
            models[2].model_ref(ID).to_string(),
            "claude-code/anthropic/haiku"
        );
    }

    #[test]
    fn normalizes_claude_model_specs() {
        assert_eq!(
            normalize_claude_model_id("claude-code/anthropic/opus").unwrap(),
            "opus"
        );
        assert_eq!(
            normalize_claude_model_id("anthropic/haiku").unwrap(),
            "haiku"
        );
        assert_eq!(normalize_claude_model_id("sonnet").unwrap(), "sonnet");
        assert!(normalize_claude_model_id("codex/openai/gpt-6.2-sol").is_err());
    }
}
