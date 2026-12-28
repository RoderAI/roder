//! The MCP servers of a running Roder.
//!
//! [`McpManager`] reads the user's and the project's config files, connects to
//! the servers in the background, and swaps their tools into the running agent.
//! It watches the files, so an edit by the user, the `roder mcp` command or the
//! agent itself takes effect without a restart.

mod definition;
mod files;
mod local;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Context;
use roder_api::mcp_servers::{
    McpServerInfo, McpServerLogin, McpServerSource, McpServerStatus, set_roder_managed,
};
use roder_api::tools::{LiveTools, ToolExecutor, ToolRegistry};
use serde_json::Value;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::client::{McpAuthRequired, McpHttpClient};
use crate::config::McpServerConfig;
use crate::oauth::{OauthSession, TokenStore, begin_login};
use crate::tool::{McpLocalTool, McpRemoteTool};
pub(crate) use local::LocalServer;

use definition::{Definition, Transport, check_name, has_credential};
use files::{Choice, Files, edit_servers, read_servers};

const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const WATCH_INTERVAL: Duration = Duration::from_secs(1);
/// How often to try a remote server again after it could not be reached.
const RETRY_INTERVAL: Duration = Duration::from_secs(60);

pub struct McpManagerConfig {
    /// The folder that holds `mcp.json`.
    pub config_dir: PathBuf,
    /// The folder sign-ins are stored in.
    pub auth_dir: PathBuf,
    /// The folder that may hold a `.mcp.json`.
    pub workspace: Option<PathBuf>,
    /// Servers added by the host. They win over a configured server of the
    /// same name and cannot be edited.
    pub built_in: Vec<McpServerConfig>,
}

/// A handle to the servers. Clones share them; the last one to go stops them.
#[derive(Clone)]
pub struct McpManager(Arc<Inner>);

struct Inner {
    files: Files,
    auth_dir: PathBuf,
    workspace: Option<PathBuf>,
    built_in: Vec<McpServerConfig>,
    live: LiveTools,
    servers: Mutex<Servers>,
    changes: watch::Sender<u64>,
}

/// What the watcher compares to notice a change.
#[derive(PartialEq)]
struct Snapshot {
    files: Vec<Option<Vec<u8>>>,
    /// Stored logins and when they were written.
    logins: Vec<(PathBuf, Option<SystemTime>)>,
}

#[derive(Default)]
struct Servers {
    by_name: BTreeMap<String, Server>,
    /// The last good contents of each config file.
    loaded: HashMap<PathBuf, Vec<Definition>>,
    problems: Vec<String>,
    next_connection: u64,
}

struct Server {
    definition: Definition,
    wanted: Wanted,
    signed_in: bool,
    /// Tells a late connection attempt that it was replaced.
    connection: u64,
    state: State,
    login: Option<Login>,
    login_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted {
    Run,
    Disabled,
    NeedsApproval,
}

enum State {
    Off,
    Connecting,
    Connected(Connection),
    NeedsLogin { challenge: Option<String> },
    Failed { reason: String, at: Instant },
}

struct Connection {
    client: Client,
    tools: Vec<Arc<dyn ToolExecutor>>,
    remote_names: Vec<String>,
}

enum Client {
    Http(McpHttpClient),
    Local(Arc<LocalServer>),
}

struct Login {
    auth_url: String,
    task: AbortHandle,
}

impl Drop for Login {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Client {
    fn close(self) {
        tokio::spawn(async move {
            match self {
                Self::Http(client) => drop(client.shutdown().await),
                Self::Local(server) => server.shutdown().await,
            }
        });
    }
}

impl McpManager {
    pub fn new(config: McpManagerConfig) -> Self {
        Self(Arc::new(Inner {
            files: Files::new(&config.config_dir, config.workspace.as_deref()),
            auth_dir: config.auth_dir,
            workspace: config.workspace,
            built_in: config.built_in,
            live: LiveTools::default(),
            servers: Mutex::default(),
            changes: watch::Sender::new(0),
        }))
    }

    /// The tools of the connected servers, for a [`ToolRegistry`].
    pub fn live_tools(&self) -> &LiveTools {
        &self.0.live
    }

    /// Connects to the configured servers and follows changes to the config
    /// files. Needs a Tokio runtime.
    pub fn start(&self) {
        let mut seen = self.0.snapshot();
        self.reload();
        let manager = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(WATCH_INTERVAL).await;
                let Some(inner) = Weak::upgrade(&manager) else {
                    return;
                };
                let manager = Self(inner);
                let now = manager.0.snapshot();
                if now != seen {
                    seen = now;
                    manager.reload();
                }
                manager.retry_unreachable();
            }
        });
    }

    /// Applies the config files. Servers whose entry did not change keep their
    /// connection.
    pub fn reload(&self) {
        let inner = &self.0;
        let choices = inner.files.project_choices();
        let store = TokenStore::new(&inner.auth_dir);
        let mut servers = inner.lock();
        servers.problems.clear();

        let mut definitions: BTreeMap<String, Definition> = BTreeMap::new();
        for (source, path) in inner.files.configs() {
            match read_servers(source, path) {
                Ok(Some(found)) => {
                    servers.loaded.insert(path.to_path_buf(), found);
                }
                // A host may delete a file with credentials once Roder has
                // read it. The servers stay until Roder exits.
                Ok(None) => {}
                Err(error) => servers
                    .problems
                    .push(format!("{}: {error:#}", path.display())),
            }
            for definition in servers.loaded.get(path).into_iter().flatten() {
                definitions.insert(definition.name.clone(), definition.clone());
            }
        }
        for config in &inner.built_in {
            definitions.insert(config.name.clone(), Definition::built_in(config.clone()));
        }

        let mut before = std::mem::take(&mut servers.by_name);
        for (name, definition) in definitions {
            let wanted = wanted(&definition, choices.get(&name));
            let signed_in = definition
                .login_url()
                .is_some_and(|url| store.has_login(&url));
            let kept = before.remove(&name).filter(|server| {
                server.definition == definition
                    && server.wanted == wanted
                    && server.signed_in == signed_in
            });
            let server = kept.unwrap_or_else(|| Server {
                definition,
                wanted,
                signed_in,
                connection: 0,
                state: State::Off,
                login: None,
                login_error: None,
            });
            servers.by_name.insert(name, server);
        }
        for (_, server) in before {
            server.state.close();
        }
        let idle: Vec<String> = servers
            .by_name
            .values()
            .filter(|server| server.wanted == Wanted::Run && matches!(server.state, State::Off))
            .map(|server| server.definition.name.clone())
            .collect();
        for name in idle {
            self.connect(&mut servers, &name);
        }
        inner.publish(&servers);
    }

    /// Starts a new connection to `name`, dropping the current one.
    fn connect(&self, servers: &mut Servers, name: &str) {
        servers.next_connection += 1;
        let connection = servers.next_connection;
        let Some(server) = servers.by_name.get_mut(name) else {
            return;
        };
        server.connection = connection;
        std::mem::replace(&mut server.state, State::Connecting).close();
        let definition = server.definition.clone();
        let manager = Arc::downgrade(&self.0);
        let auth_dir = self.0.auth_dir.clone();
        let workspace = self.0.workspace.clone();
        tokio::spawn(async move {
            let state = open(&definition, auth_dir, workspace).await;
            let Some(inner) = Weak::upgrade(&manager) else {
                return state.close();
            };
            let mut servers = inner.lock();
            match servers.by_name.get_mut(&definition.name) {
                Some(server) if server.connection == connection => server.state = state,
                _ => return state.close(),
            }
            inner.publish(&servers);
        });
    }

    /// A remote server can come back, for example once a laptop is online. A
    /// local one that does not start needs a fix first.
    fn retry_unreachable(&self) {
        let mut servers = self.0.lock();
        let due: Vec<String> = servers
            .by_name
            .values()
            .filter(|server| !server.definition.is_local())
            .filter(|server| {
                matches!(&server.state, State::Failed { at, .. } if at.elapsed() >= RETRY_INTERVAL)
            })
            .map(|server| server.definition.name.clone())
            .collect();
        for name in &due {
            self.connect(&mut servers, name);
        }
    }

    pub fn servers(&self) -> Vec<McpServerInfo> {
        self.0.lock().by_name.values().map(Server::info).collect()
    }

    /// Config files that could not be read.
    pub fn problems(&self) -> Vec<String> {
        self.0.lock().problems.clone()
    }

    fn server(&self, name: &str) -> anyhow::Result<McpServerInfo> {
        self.0
            .lock()
            .by_name
            .get(name)
            .map(Server::info)
            .with_context(|| format!("there is no MCP server named {name:?}"))
    }

    /// Waits until no server is connecting, or `limit` has passed.
    pub async fn wait_until_settled(&self, limit: Duration) {
        self.wait_for(limit, |servers| {
            !servers
                .by_name
                .values()
                .any(|server| matches!(server.state, State::Connecting))
        })
        .await;
    }

    /// Waits for a started sign-in to end, and says how it went.
    pub async fn wait_for_login(&self, name: &str) -> anyhow::Result<()> {
        self.wait_for(Duration::from_secs(11 * 60), |servers| {
            servers
                .by_name
                .get(name)
                .is_none_or(|server| server.login.is_none())
        })
        .await;
        let servers = self.0.lock();
        let server = servers
            .by_name
            .get(name)
            .with_context(|| format!("{name} was removed"))?;
        match &server.login_error {
            Some(error) => anyhow::bail!("{error}"),
            None => Ok(()),
        }
    }

    async fn wait_for(&self, limit: Duration, done: impl Fn(&Servers) -> bool) {
        let mut changes = self.0.changes.subscribe();
        let deadline = Instant::now() + limit;
        loop {
            changes.borrow_and_update();
            if done(&self.0.lock()) {
                return;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if !matches!(
                tokio::time::timeout(left, changes.changed()).await,
                Ok(Ok(()))
            ) {
                return;
            }
        }
    }

    /// Adds or replaces a server in the user's file, or the project's.
    pub fn add(&self, name: &str, entry: Value, project: bool) -> anyhow::Result<()> {
        check_name(name)?;
        let path = if project {
            let path = self.0.files.project.as_ref();
            path.context("there is no project folder")?
        } else {
            &self.0.files.user
        };
        let definition = Definition {
            name: name.to_string(),
            source: McpServerSource::User,
            path: None,
            entry: entry.clone(),
            built_in: None,
        };
        anyhow::ensure!(
            definition.is_local() != entry["url"].is_string(),
            "give either a \"url\" or a \"command\""
        );
        edit_servers(path, |servers| {
            servers.insert(name.to_string(), entry);
            Ok(())
        })?;
        if project {
            self.0.files.set_choice(
                name,
                Some(Choice {
                    enabled: true,
                    digest: definition.digest(),
                }),
            )?;
        }
        self.reload();
        Ok(())
    }

    /// Removes a server from its file, along with its sign-in.
    pub fn remove(&self, name: &str) -> anyhow::Result<()> {
        let definition = self.editable(name)?;
        if let Some(url) = definition.login_url() {
            TokenStore::new(&self.0.auth_dir).delete(&url)?;
        }
        let path = definition.path.as_deref().context("no config file")?;
        edit_servers(path, |servers| {
            servers.shift_remove(name);
            Ok(())
        })?;
        if definition.source == McpServerSource::Project {
            self.0.files.set_choice(name, None)?;
        }
        self.reload();
        Ok(())
    }

    /// Turns a server on or off. Turning on a project server approves what its
    /// entry says now.
    pub fn set_enabled(&self, name: &str, enabled: bool) -> anyhow::Result<()> {
        let definition = self.editable(name)?;
        if definition.source == McpServerSource::Project {
            self.0.files.set_choice(
                name,
                Some(Choice {
                    enabled,
                    digest: definition.digest(),
                }),
            )?;
        } else {
            let path = definition.path.as_deref().context("no config file")?;
            edit_servers(path, |servers| {
                let entry = servers
                    .get_mut(name)
                    .and_then(Value::as_object_mut)
                    .with_context(|| format!("{name} is no longer in {}", path.display()))?;
                entry.shift_remove("enabled");
                entry.shift_remove("disabled");
                if !enabled {
                    entry.insert("disabled".to_string(), Value::Bool(true));
                }
                Ok(())
            })?;
        }
        self.reload();
        Ok(())
    }

    /// Drops the connection to a server and makes a new one.
    pub fn reconnect(&self, name: &str) -> anyhow::Result<()> {
        self.reload();
        let mut servers = self.0.lock();
        let server = servers
            .by_name
            .get(name)
            .with_context(|| format!("there is no MCP server named {name:?}"))?;
        match server.wanted {
            Wanted::Run => self.connect(&mut servers, name),
            Wanted::Disabled | Wanted::NeedsApproval => {
                anyhow::bail!("{name} is off; enable it first")
            }
        }
        self.0.publish(&servers);
        Ok(())
    }

    /// Starts a sign-in and returns the page to open. The server connects once
    /// the user finishes there.
    pub async fn login(&self, name: &str) -> anyhow::Result<String> {
        let (definition, challenge) = {
            let servers = self.0.lock();
            let server = servers
                .by_name
                .get(name)
                .with_context(|| format!("there is no MCP server named {name:?}"))?;
            anyhow::ensure!(
                server.wanted == Wanted::Run,
                "{name} is off; enable it before signing in"
            );
            let challenge = match &server.state {
                State::NeedsLogin { challenge } => challenge.clone(),
                _ => None,
            };
            (server.definition.clone(), challenge)
        };
        let url = definition.login_url();
        let (Some(url), Transport::Http { oauth, .. }) = (url, definition.transport()?) else {
            anyhow::bail!("{name} does not use a sign-in");
        };
        let pending = begin_login(&url, &oauth, challenge.as_deref(), &self.0.auth_dir)
            .await
            .with_context(|| format!("sign in to {name}"))?;
        let auth_url = pending.auth_url.clone();

        let mut servers = self.0.lock();
        let server = servers
            .by_name
            .get_mut(name)
            .filter(|server| server.definition == definition)
            .with_context(|| format!("{name} changed; try again"))?;
        let manager = Arc::downgrade(&self.0);
        let (started, ready) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn({
            let name = name.to_string();
            async move {
                let _ = ready.await;
                let outcome = pending.finish().await;
                if let Some(inner) = Weak::upgrade(&manager) {
                    Self(inner).login_finished(&name, outcome);
                }
            }
        });
        server.login_error = None;
        server.login = Some(Login {
            auth_url: auth_url.clone(),
            task: task.abort_handle(),
        });
        let _ = started.send(());
        self.0.publish(&servers);
        Ok(auth_url)
    }

    fn login_finished(&self, name: &str, outcome: anyhow::Result<()>) {
        let mut servers = self.0.lock();
        let Some(server) = servers.by_name.get_mut(name) else {
            return;
        };
        server.login = None;
        match outcome {
            Ok(()) => {
                server.signed_in = true;
                self.connect(&mut servers, name);
            }
            Err(error) => server.login_error = Some(format!("{error:#}")),
        }
        self.0.publish(&servers);
    }

    /// Forgets the sign-in to a server.
    pub fn logout(&self, name: &str) -> anyhow::Result<()> {
        let url = {
            let servers = self.0.lock();
            let server = servers.by_name.get(name);
            let server =
                server.with_context(|| format!("there is no MCP server named {name:?}"))?;
            server.definition.login_url()
        };
        let url = url.with_context(|| format!("{name} does not use a sign-in"))?;
        TokenStore::new(&self.0.auth_dir).delete(&url)?;
        self.reload();
        Ok(())
    }

    fn editable(&self, name: &str) -> anyhow::Result<Definition> {
        self.reload();
        let info = self.server(name)?;
        anyhow::ensure!(
            info.source != McpServerSource::BuiltIn,
            "{name} is part of Roder and cannot be changed here"
        );
        Ok(self.0.lock().by_name[name].definition.clone())
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Servers> {
        self.servers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Everything whose change calls for a reload, including a sign-in made by
    /// another Roder.
    fn snapshot(&self) -> Snapshot {
        let logins = std::fs::read_dir(TokenStore::new(&self.auth_dir).dir())
            .into_iter()
            .flatten()
            .flatten()
            .map(|file| {
                let changed = file.metadata().and_then(|meta| meta.modified()).ok();
                (file.path(), changed)
            })
            .collect();
        Snapshot {
            files: self.files.snapshot(),
            logins,
        }
    }

    /// Gives the agent the tools of the connected servers, and tells waiters
    /// that something changed.
    fn publish(&self, servers: &Servers) {
        let mut registry = ToolRegistry::default();
        let mut managed = HashSet::new();
        for server in servers.by_name.values() {
            if let State::Connected(connection) = &server.state {
                for tool in &connection.tools {
                    // Two tools of one server can share a name; keep the first.
                    let _ = registry.register(tool.clone());
                }
            }
            if server.only_roder_may_run() {
                managed.extend(
                    self.files
                        .configs()
                        .map(|(_, path)| (path.to_path_buf(), server.definition.name.clone())),
                );
            }
        }
        self.live.replace(registry);
        set_roder_managed(managed);
        self.changes.send_modify(|changes| *changes += 1);
    }
}

fn wanted(definition: &Definition, choice: Option<&Choice>) -> Wanted {
    if definition.source == McpServerSource::Project {
        match choice {
            Some(choice) if !choice.enabled => return Wanted::Disabled,
            Some(choice) if choice.digest == definition.digest() => return Wanted::Run,
            _ => {}
        }
        if definition.disabled_in_file() {
            return Wanted::Disabled;
        }
        // Opening a repository must not run its programs or send it secrets.
        if definition.is_local() || definition.reads_environment() {
            return Wanted::NeedsApproval;
        }
        return Wanted::Run;
    }
    if definition.disabled_in_file() {
        Wanted::Disabled
    } else {
        Wanted::Run
    }
}

async fn open(definition: &Definition, auth_dir: PathBuf, workspace: Option<PathBuf>) -> State {
    let result = async {
        match definition.transport()? {
            Transport::Http { config, .. } => open_http(definition, config, auth_dir).await,
            Transport::Local {
                command,
                args,
                env,
                cwd,
            } => {
                let config = local::launch_config(
                    &definition.name,
                    &command,
                    args,
                    env,
                    cwd.as_deref(),
                    workspace.as_deref(),
                )?;
                let (server, found) = LocalServer::start(config).await?;
                let server = Arc::new(server);
                Ok(Connection {
                    remote_names: found.iter().map(|tool| tool.name.clone()).collect(),
                    tools: found
                        .into_iter()
                        .map(|descriptor| {
                            let server = server.clone();
                            Arc::new(McpLocalTool { server, descriptor }) as Arc<dyn ToolExecutor>
                        })
                        .collect(),
                    client: Client::Local(server),
                })
            }
        }
    };
    match result.await {
        Ok(connection) => State::Connected(connection),
        Err(error) => match error.downcast_ref::<McpAuthRequired>() {
            Some(required) => State::NeedsLogin {
                challenge: required.challenge.clone(),
            },
            None => State::Failed {
                reason: format!("{error:#}"),
                at: Instant::now(),
            },
        },
    }
}

async fn open_http(
    definition: &Definition,
    config: McpServerConfig,
    auth_dir: PathBuf,
) -> anyhow::Result<Connection> {
    let sign_in = definition.built_in.is_none() && !has_credential(&config);
    let url = config.url.clone();
    let mut client = McpHttpClient::new(config)?;
    if sign_in {
        client = client.with_oauth(Arc::new(OauthSession::new(&url, &auth_dir)?));
    }
    let found = tokio::time::timeout(HTTP_CONNECT_TIMEOUT, client.list_tools())
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "no answer within {} seconds",
                HTTP_CONNECT_TIMEOUT.as_secs()
            )
        })??;
    Ok(Connection {
        remote_names: found.iter().map(|tool| tool.name.clone()).collect(),
        tools: found
            .into_iter()
            .map(|tool| Arc::new(McpRemoteTool::new(client.clone(), tool)) as Arc<dyn ToolExecutor>)
            .collect(),
        client: Client::Http(client),
    })
}

impl State {
    fn close(self) {
        if let Self::Connected(connection) = self {
            connection.client.close();
        }
    }
}

impl Server {
    fn info(&self) -> McpServerInfo {
        let mut error = self.login_error.clone();
        let mut tools = Vec::new();
        let status = match (&self.state, self.wanted) {
            _ if self.login.is_some() => McpServerStatus::SigningIn,
            (_, Wanted::Disabled) => McpServerStatus::Disabled,
            (_, Wanted::NeedsApproval) => McpServerStatus::NeedsApproval,
            (State::Off | State::Connecting, _) => McpServerStatus::Connecting,
            (State::NeedsLogin { .. }, _) => McpServerStatus::NeedsLogin,
            (State::Failed { reason, .. }, _) => {
                error = Some(reason.clone());
                McpServerStatus::Failed
            }
            (State::Connected(connection), _) => {
                tools.clone_from(&connection.remote_names);
                if connection.login_rejected() {
                    McpServerStatus::NeedsLogin
                } else {
                    McpServerStatus::Connected
                }
            }
        };
        // A server that connects without asking for a sign-in needs none.
        let open = status == McpServerStatus::Connected && !self.signed_in;
        let login = match self.definition.login_url() {
            Some(_) if self.signed_in && status != McpServerStatus::NeedsLogin => {
                McpServerLogin::SignedIn
            }
            Some(_) if !open => McpServerLogin::SignedOut,
            _ => McpServerLogin::None,
        };
        McpServerInfo {
            name: self.definition.name.clone(),
            source: self.definition.source,
            path: self.definition.path.clone(),
            target: self.definition.target(),
            variables: self.definition.variables(),
            enabled: self.wanted == Wanted::Run,
            status,
            error,
            login,
            auth_url: self.login.as_ref().map(|login| login.auth_url.clone()),
            tools,
        }
    }

    /// Whether Claude Code must not load this entry by itself.
    fn only_roder_may_run(&self) -> bool {
        self.wanted != Wanted::Run
            || self.definition.is_local()
            || self.definition.reads_environment()
            || self.signed_in
            || matches!(self.state, State::NeedsLogin { .. })
    }
}

impl Connection {
    fn login_rejected(&self) -> bool {
        match &self.client {
            Client::Http(client) => client.oauth().is_some_and(OauthSession::rejected),
            Client::Local(_) => false,
        }
    }
}

#[cfg(test)]
mod tests;
