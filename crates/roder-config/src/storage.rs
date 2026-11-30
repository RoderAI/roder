use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::default_true;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionsConfig {
    #[serde(default = "default_session_store")]
    pub store: String,
    pub postgres: Option<PostgresSessionConfig>,
    pub mysql: Option<MysqlSessionConfig>,
}

impl Default for SessionsConfig {
    fn default() -> Self {
        Self {
            store: default_session_store(),
            postgres: None,
            mysql: None,
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PostgresSessionConfig {
    pub database_url: Option<String>,
    pub database_url_env: Option<String>,
    pub tenant_id: Option<String>,
    pub tenant_id_env: Option<String>,
    pub max_connections: Option<u32>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MysqlSessionConfig {
    pub database_url: Option<String>,
    pub database_url_env: Option<String>,
    pub tenant_id: Option<String>,
    pub tenant_id_env: Option<String>,
    pub max_connections: Option<u32>,
}

fn default_session_store() -> String {
    "jsonl".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoriesConfig {
    /// Memory store backend: "sqlite" (default) or "honcho".
    pub backend: Option<String>,
    pub store_path: Option<PathBuf>,
    pub embedding_provider: Option<String>,
    pub embedding_model: Option<String>,
    #[serde(default = "default_true")]
    pub project_enabled: bool,
    #[serde(default)]
    pub global_enabled: bool,
    #[serde(default)]
    pub include_global_with_project: bool,
    pub honcho: Option<HonchoMemoriesConfig>,
}

impl Default for MemoriesConfig {
    fn default() -> Self {
        Self {
            backend: None,
            store_path: None,
            embedding_provider: Some("openai".to_string()),
            embedding_model: Some("text-embedding-3-large".to_string()),
            project_enabled: true,
            global_enabled: false,
            include_global_with_project: false,
            honcho: None,
        }
    }
}

/// `[knowledge]` config block (roadmap phase 93). The markdown engine
/// (`roder-ext-knowledge-md`) is the only backend today; future engines
/// select through `backend`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnowledgeConfig {
    /// Knowledge store backend: "markdown" (default).
    pub backend: Option<String>,
    /// Store base path; defaults to `<roder-home>/knowledge`.
    pub store_path: Option<PathBuf>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Inject relevant knowledge into turns.
    #[serde(default = "default_true")]
    pub recall: bool,
    /// Documents injected per turn at most.
    pub recall_limit: Option<usize>,
}

impl Default for KnowledgeConfig {
    fn default() -> Self {
        Self {
            backend: None,
            store_path: None,
            enabled: true,
            recall: true,
            recall_limit: None,
        }
    }
}

/// Settings for the Honcho memory backend. The api key itself is never
/// stored in config; `api_key_env` only names the environment variable that
/// holds it.
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HonchoMemoriesConfig {
    pub base_url: Option<String>,
    pub workspace_id: Option<String>,
    pub peer_id: Option<String>,
    pub session_id: Option<String>,
    pub api_key_env: Option<String>,
}
