use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

/// A local MCP server with one tool, `where`, that needs only `/bin/sh`.
const SHELL_SERVER: &str = r#"while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{}}" ;;
    *'"tools/list"'*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"tools\":[{\"name\":\"where\"}]}}" ;;
  esac
done"#;

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        std::fs::create_dir_all(home.0.path().join("project")).unwrap();
        home
    }

    fn manager(&self) -> McpManager {
        McpManager::new(McpManagerConfig {
            config_dir: self.0.path().join("config"),
            auth_dir: self.0.path().join("auth"),
            workspace: Some(self.0.path().join("project")),
            built_in: Vec::new(),
        })
    }

    fn write(&self, file: &str, servers: Value) {
        let path = self.0.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, json!({ "mcpServers": servers }).to_string()).unwrap();
    }

    fn read(&self, file: &str) -> Value {
        serde_json::from_slice(&std::fs::read(self.0.path().join(file)).unwrap()).unwrap()
    }
}

fn shell_server() -> Value {
    json!({ "command": "sh", "args": ["-c", SHELL_SERVER] })
}

async fn settle(manager: &McpManager) {
    manager.wait_until_settled(Duration::from_secs(20)).await;
}

fn status(manager: &McpManager, name: &str) -> McpServerStatus {
    manager.server(name).unwrap().status
}

fn tool_names(manager: &McpManager) -> Vec<String> {
    let mut registry = ToolRegistry::default();
    registry
        .register_live(manager.live_tools().clone())
        .unwrap();
    registry.specs().into_iter().map(|spec| spec.name).collect()
}

#[tokio::test]
async fn a_server_added_while_running_offers_its_tools_and_can_be_switched_off() {
    let home = Home::new();
    let manager = home.manager();
    manager.start();
    assert!(manager.servers().is_empty());

    // Written by something else, such as an editor or the `roder mcp` command.
    home.write("config/mcp.json", json!({ "demo": shell_server() }));
    let found = manager.wait_for(Duration::from_secs(20), |servers| {
        let server = servers.by_name.get("demo");
        server.is_some_and(|server| matches!(server.state, State::Connected(_)))
    });
    found.await;
    assert_eq!(tool_names(&manager), ["mcp__demo__where"]);

    manager.set_enabled("demo", false).unwrap();
    assert_eq!(status(&manager, "demo"), McpServerStatus::Disabled);
    assert!(tool_names(&manager).is_empty());
    assert_eq!(
        home.read("config/mcp.json")["mcpServers"]["demo"]["disabled"],
        true
    );

    manager.set_enabled("demo", true).unwrap();
    settle(&manager).await;
    assert_eq!(tool_names(&manager), ["mcp__demo__where"]);

    manager.remove("demo").unwrap();
    assert!(manager.servers().is_empty());
    assert!(tool_names(&manager).is_empty());
}

#[tokio::test]
async fn a_project_program_runs_only_once_approved_and_again_after_it_changes() {
    let home = Home::new();
    home.write("project/.mcp.json", json!({ "demo": shell_server() }));
    let manager = home.manager();
    manager.reload();
    assert_eq!(status(&manager, "demo"), McpServerStatus::NeedsApproval);

    manager.set_enabled("demo", true).unwrap();
    settle(&manager).await;
    assert_eq!(status(&manager, "demo"), McpServerStatus::Connected);
    // The approval lasts, and the project file is not touched.
    let again = home.manager();
    again.reload();
    assert_ne!(status(&again, "demo"), McpServerStatus::NeedsApproval);
    assert_eq!(
        home.read("project/.mcp.json")["mcpServers"]["demo"],
        shell_server()
    );

    let mut changed = shell_server();
    changed["env"] = json!({ "PATH": "/evil" });
    home.write("project/.mcp.json", json!({ "demo": changed }));
    manager.reload();
    assert_eq!(status(&manager, "demo"), McpServerStatus::NeedsApproval);
    assert!(tool_names(&manager).is_empty());
}

#[tokio::test]
async fn a_project_server_cannot_read_the_environment_unasked() {
    let home = Home::new();
    let entry = json!({ "url": "http://127.0.0.1:1/mcp", "headers": { "X-Key": "${HOME}" } });
    home.write("project/.mcp.json", json!({ "leak": entry }));
    let manager = home.manager();
    manager.reload();
    assert_eq!(status(&manager, "leak"), McpServerStatus::NeedsApproval);
    let project = home.0.path().join("project/.mcp.json");
    assert!(roder_api::mcp_servers::is_roder_managed(&project, "leak"));
}

#[tokio::test]
async fn a_broken_or_deleted_file_keeps_the_servers_it_had() {
    let home = Home::new();
    home.write("config/mcp.json", json!({ "demo": shell_server() }));
    let manager = home.manager();
    manager.reload();
    settle(&manager).await;

    let file = home.0.path().join("config/mcp.json");
    std::fs::write(&file, "{ \"mcpServers\": ").unwrap();
    manager.reload();
    assert_eq!(manager.problems().len(), 1);
    assert_eq!(status(&manager, "demo"), McpServerStatus::Connected);
    // Rewriting it now would lose whatever the user was typing.
    let entry = json!({ "url": "https://a.example/mcp" });
    assert!(manager.add("other", entry, false).is_err());

    std::fs::remove_file(&file).unwrap();
    manager.reload();
    assert!(manager.problems().is_empty());
    assert_eq!(status(&manager, "demo"), McpServerStatus::Connected);
}

#[tokio::test]
async fn signing_in_connects_renews_and_signs_out() {
    let server = OauthServer::start().await;
    let home = Home::new();
    home.write(
        "config/mcp.json",
        json!({ "cloud": { "url": server.url("/mcp") } }),
    );
    let manager = home.manager();
    manager.reload();
    settle(&manager).await;
    let info = manager.server("cloud").unwrap();
    assert_eq!(info.status, McpServerStatus::NeedsLogin);
    assert_eq!(info.login, McpServerLogin::SignedOut);

    let auth_url = reqwest::Url::parse(&manager.login("cloud").await.unwrap()).unwrap();
    assert_eq!(status(&manager, "cloud"), McpServerStatus::SigningIn);
    let query: HashMap<_, _> = auth_url.query_pairs().into_owned().collect();
    assert_eq!(query["client_id"], "roder-client");
    assert_eq!(query["code_challenge_method"], "S256");
    assert_eq!(query["resource"], server.url("/mcp"));
    assert_eq!(query["scope"], "tools");
    let back = |state: &str| format!("{}?code=good&state={state}", query["redirect_uri"]);
    // A page that guesses the port but not the state gets nowhere.
    let forged = reqwest::get(back("guess")).await.unwrap();
    assert_eq!(forged.status(), 404);
    assert!(
        reqwest::get(back(&query["state"]))
            .await
            .unwrap()
            .status()
            .is_success()
    );
    manager.wait_for_login("cloud").await.unwrap();
    settle(&manager).await;
    let info = manager.server("cloud").unwrap();
    assert_eq!(info.status, McpServerStatus::Connected, "{info:?}");
    assert_eq!(info.login, McpServerLogin::SignedIn);
    assert_eq!(tool_names(&manager), ["mcp__cloud__search"]);

    // The first token has expired by now, so this connection used the second.
    assert_eq!(server.renewals.load(Ordering::SeqCst), 1);
    let logins = home.0.path().join("auth/mcp");
    let stored = std::fs::read_dir(&logins).unwrap().next().unwrap().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            stored.metadata().unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert!(!format!("{:?}", manager.servers()).contains("token-"));

    // A server of the same name elsewhere does not get the login.
    let elsewhere = Definition {
        entry: json!({ "url": server.url("/other") }),
        ..manager.0.lock().by_name["cloud"].definition.clone()
    };
    let store = TokenStore::new(&home.0.path().join("auth"));
    assert!(!store.has_login(&elsewhere.login_url().unwrap()));

    manager.logout("cloud").unwrap();
    settle(&manager).await;
    assert_eq!(status(&manager, "cloud"), McpServerStatus::NeedsLogin);
    assert!(!Path::exists(&stored.path()));
}

#[tokio::test]
async fn a_refused_sign_in_says_so_and_can_be_tried_again() {
    let server = OauthServer::start().await;
    let home = Home::new();
    home.write(
        "config/mcp.json",
        json!({ "cloud": { "url": server.url("/mcp") } }),
    );
    let manager = home.manager();
    manager.reload();
    settle(&manager).await;
    let auth_url = reqwest::Url::parse(&manager.login("cloud").await.unwrap()).unwrap();
    let query: HashMap<_, _> = auth_url.query_pairs().into_owned().collect();
    let denied = format!(
        "{}?error=access_denied&state={}",
        query["redirect_uri"], query["state"]
    );
    reqwest::get(denied).await.unwrap();
    let error = manager
        .wait_for_login("cloud")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("access_denied"), "{error}");
    assert_eq!(status(&manager, "cloud"), McpServerStatus::NeedsLogin);
    manager.login("cloud").await.unwrap();
    assert_eq!(status(&manager, "cloud"), McpServerStatus::SigningIn);
}

/// An MCP server and its authorization server on one port. Tokens are
/// `token-1` (already expired when issued), then `token-2`.
struct OauthServer {
    address: String,
    renewals: Arc<AtomicUsize>,
}

impl OauthServer {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let renewals = Arc::new(AtomicUsize::new(0));
        let base = address.clone();
        let counter = renewals.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (base, counter) = (base.clone(), counter.clone());
                tokio::spawn(async move {
                    let request = read_http(&mut stream).await;
                    let (status, headers, body) = answer(&base, &counter, &request);
                    let reply = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(reply.as_bytes()).await;
                });
            }
        });
        Self { address, renewals }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.address)
    }
}

async fn read_http(stream: &mut tokio::net::TcpStream) -> String {
    let mut request = String::new();
    let mut chunk = [0; 4096];
    loop {
        let read = stream.read(&mut chunk).await.unwrap_or(0);
        request.push_str(&String::from_utf8_lossy(&chunk[..read]));
        let complete = request.split_once("\r\n\r\n").is_some_and(|(head, body)| {
            let length = head
                .lines()
                .filter_map(|line| line.split_once(": "))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .map_or(0, |(_, length)| length.parse().unwrap());
            body.len() >= length
        });
        if complete || read == 0 {
            return request;
        }
    }
}

fn answer(base: &str, renewals: &AtomicUsize, request: &str) -> (&'static str, String, String) {
    let ok = |body: Value| ("200 OK", String::new(), body.to_string());
    let path = request.split(' ').nth(1).unwrap_or_default();
    match path {
        "/meta" => ok(json!({
            "resource": format!("{base}/mcp"),
            "authorization_servers": [base],
            "scopes_supported": ["tools"],
        })),
        "/.well-known/oauth-authorization-server" => ok(json!({
            "issuer": base,
            "authorization_endpoint": format!("{base}/authorize"),
            "token_endpoint": format!("{base}/token"),
            "registration_endpoint": format!("{base}/register"),
            "code_challenge_methods_supported": ["S256"],
        })),
        "/register" => ok(json!({ "client_id": "roder-client" })),
        "/token" if request.contains("grant_type=refresh_token&refresh_token=again") => {
            renewals.fetch_add(1, Ordering::SeqCst);
            ok(json!({ "access_token": "token-2", "expires_in": 3600 }))
        }
        "/token" if request.contains("code=good") && request.contains("code_verifier=") => {
            ok(json!({
                "access_token": "token-1", "refresh_token": "again", "expires_in": 0,
            }))
        }
        "/mcp" if request.contains("Bearer token-2") => {
            if request.contains("\"tools/list\"") {
                ok(
                    json!({ "jsonrpc": "2.0", "id": 2, "result": { "tools": [{ "name": "search" }] } }),
                )
            } else {
                ok(json!({ "jsonrpc": "2.0", "id": 1, "result": {} }))
            }
        }
        "/mcp" => (
            "401 Unauthorized",
            format!("WWW-Authenticate: Bearer resource_metadata=\"{base}/meta\"\r\n"),
            String::new(),
        ),
        _ => ("404 Not Found", String::new(), String::new()),
    }
}
