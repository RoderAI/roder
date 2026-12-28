//! MCP servers Roder is configured with, and which of them only Roder may run.
//!
//! The Claude Code provider hands MCP config files straight to its CLI. Some of
//! those servers must not start that way: ones the user turned off or has not
//! approved, ones Roder already runs, and ones only Roder is signed in to. The
//! MCP manager records them here, so the provider can skip them without either
//! crate depending on the other.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, PoisonError, RwLock};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpServerSource {
    /// `mcp.json` in Roder's config folder.
    User,
    /// `.mcp.json` in the workspace.
    Project,
    /// Added by Roder itself; not editable.
    BuiltIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpServerStatus {
    Disabled,
    /// A project server that would run a program or read environment variables.
    /// It stays off until the user enables it.
    NeedsApproval,
    Connecting,
    NeedsLogin,
    SigningIn,
    Connected,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpServerLogin {
    /// Sign-in does not apply: a local program, or a configured credential.
    None,
    SignedOut,
    SignedIn,
}

/// One configured server and its live state. Never carries header or
/// environment values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerInfo {
    pub name: String,
    pub source: McpServerSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    /// The URL, or the command line as written in the config file.
    pub target: String,
    /// Names of the environment variables the entry sets or reads.
    pub variables: Vec<String>,
    pub enabled: bool,
    pub status: McpServerStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub login: McpServerLogin,
    /// The page to finish signing in on, while `status` is `signingIn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_url: Option<String>,
    /// Tool names as the server reports them.
    pub tools: Vec<String>,
}

type Claims = HashSet<(PathBuf, String)>;

fn claims() -> &'static RwLock<Claims> {
    static CLAIMS: OnceLock<RwLock<Claims>> = OnceLock::new();
    CLAIMS.get_or_init(Default::default)
}

/// Replaces the servers, by config file and name, that only Roder may run.
pub fn set_roder_managed(servers: Claims) {
    *claims().write().unwrap_or_else(PoisonError::into_inner) = servers;
}

/// Whether the server `name` in the config file `path` is left to Roder.
pub fn is_roder_managed(path: &Path, name: &str) -> bool {
    claims()
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&(path.to_path_buf(), name.to_string()))
}
