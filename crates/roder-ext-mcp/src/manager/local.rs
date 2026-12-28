//! A local MCP server Roder launches and, if it exits, launches again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Context;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::client::{McpToolDescriptor, McpToolOutcome};
use crate::stdio::McpStdioClient;
use crate::stdio_process::McpStdioServerConfig;

/// Long enough for `npx` or `uvx` to download the server on first use.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(90);
const LIST_TIMEOUT: Duration = Duration::from_secs(30);
const CALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// All a server sees of Roder's environment, besides its own `env`. API keys
/// in the shell Roder started from stay out.
const INHERITED_ENV: [&str; 14] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LC_ALL",
    "TMPDIR",
    "TMP",
    "TEMP",
    "SystemRoot",
    "COMSPEC",
    "PATHEXT",
    "USERPROFILE",
];

pub(crate) struct LocalServer {
    config: McpStdioServerConfig,
    client: Mutex<Arc<McpStdioClient>>,
    closed: AtomicBool,
}

impl LocalServer {
    pub async fn start(
        config: McpStdioServerConfig,
    ) -> anyhow::Result<(Self, Vec<McpToolDescriptor>)> {
        let client = McpStdioClient::start(config.clone()).await?;
        let tools = client.list_tools(LIST_TIMEOUT).await?;
        let server = Self {
            config,
            client: Mutex::new(Arc::new(client)),
            closed: AtomicBool::new(false),
        };
        Ok((server, tools))
    }

    pub fn name(&self) -> &str {
        &self.config.name
    }

    pub async fn call_tool(&self, name: &str, arguments: Value) -> anyhow::Result<McpToolOutcome> {
        let client = {
            let mut client = self.client.lock().await;
            anyhow::ensure!(
                !self.closed.load(Ordering::SeqCst),
                "MCP server {} was turned off or reloaded",
                self.config.name
            );
            if client.has_exited() {
                *client = Arc::new(McpStdioClient::start(self.config.clone()).await?);
            }
            client.clone()
        };
        client.call_tool(name, arguments, CALL_TIMEOUT).await
    }

    pub async fn shutdown(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let client = self.client.lock().await.clone();
        client.shutdown().await;
    }
}

/// Resolves how to launch a server. Relative paths are relative to `workspace`.
pub(super) fn launch_config(
    name: &str,
    command: &str,
    args: Vec<String>,
    env: BTreeMap<String, String>,
    cwd: Option<&str>,
    workspace: Option<&Path>,
) -> anyhow::Result<McpStdioServerConfig> {
    let base = match workspace {
        Some(workspace) => workspace.to_path_buf(),
        None => std::env::current_dir()?,
    };
    let cwd = cwd.map_or(base.clone(), |cwd| base.join(home_path(cwd)));
    let redact = env
        .iter()
        .filter(|(name, _)| holds_secret(name))
        .map(|(_, value)| value.clone())
        .collect();
    let mut full_env: BTreeMap<String, String> = INHERITED_ENV
        .iter()
        .filter_map(|name| Some((name.to_string(), std::env::var(name).ok()?)))
        .collect();
    full_env.extend(env);
    let search = full_env.get("PATH").map(String::as_str).unwrap_or_default();
    Ok(McpStdioServerConfig {
        name: name.to_string(),
        program: find_program(command, search, &cwd)?,
        args,
        cwd: Some(cwd),
        env: full_env,
        redact,
        startup_timeout: STARTUP_TIMEOUT,
    })
}

/// Ordinary settings stay readable: hiding a value like `production` would
/// garble the server's output.
fn holds_secret(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASS",
        "CREDENTIAL",
        "AUTH",
        "DSN",
    ]
    .iter()
    .any(|word| name.contains(word))
}

fn home_path(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

fn find_program(command: &str, search: &str, cwd: &Path) -> anyhow::Result<PathBuf> {
    let command = home_path(command);
    if command.components().count() > 1 {
        let program = cwd.join(&command);
        anyhow::ensure!(program.is_file(), "{} does not exist", program.display());
        return Ok(program);
    }
    let extensions: &[&str] = if cfg!(windows) {
        &["exe", "cmd", "bat"]
    } else {
        &[]
    };
    std::env::split_paths(search)
        .flat_map(|dir| {
            let program = dir.join(&command);
            let named = extensions
                .iter()
                .map(|extension| program.with_extension(extension))
                .collect::<Vec<_>>();
            named.into_iter().chain([program])
        })
        .find(|program| program.is_file())
        .with_context(|| {
            format!(
                "{} is not installed, or not on Roder's PATH",
                command.display()
            )
        })
}
