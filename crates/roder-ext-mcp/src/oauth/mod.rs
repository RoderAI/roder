//! Sign-in for remote MCP servers (MCP authorization, OAuth 2.1 with PKCE).
//!
//! [`begin_login`] finds the server's authorization server, registers Roder
//! with it, and returns the page to open; the browser then calls back to a
//! listener on this machine. Tokens are stored per server URL, so a server of
//! the same name at another URL never receives them.

mod callback;
mod discovery;
mod session;
mod store;

use std::path::Path;

use base64::Engine;
use rand::RngExt;
use reqwest::Url;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use callback::CallbackListener;
use discovery::AuthServer;
pub use session::OauthSession;
use store::{StoredLogin, now_secs};
pub(crate) use store::{TokenStore, sha256_hex, write_private};

/// The optional `oauth` object of a server entry, for authorization servers
/// that do not register clients on request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OauthClientConfig {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub scopes: Vec<String>,
    /// Fixed port of the `http://localhost:<port>/callback` redirect address.
    pub callback_port: Option<u16>,
}

/// A sign-in waiting for the user to finish in the browser.
pub struct PendingLogin {
    pub auth_url: String,
    listener: CallbackListener,
    exchange: Exchange,
}

struct Exchange {
    http: reqwest::Client,
    store: TokenStore,
    login: StoredLogin,
    state: String,
    verifier: String,
    redirect_uri: String,
    issuer: Option<String>,
}

pub(crate) fn http_client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        // A redirect could carry a code or refresh token to another host.
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

/// Prepares a sign-in to the MCP server at `server_url`. `challenge` is the
/// `WWW-Authenticate` header of its 401 response, when there was one.
pub async fn begin_login(
    server_url: &str,
    client: &OauthClientConfig,
    challenge: Option<&str>,
    auth_dir: &Path,
) -> anyhow::Result<PendingLogin> {
    let http = http_client()?;
    let server = Url::parse(server_url)?;
    let auth = discovery::discover(&http, &server, challenge).await?;
    let listener = CallbackListener::bind(client.callback_port.unwrap_or(0)).await?;
    let redirect_uri = listener.redirect_uri();
    let registered = register_client(&http, &auth, client, &redirect_uri).await?;
    let scope = if client.scopes.is_empty() {
        auth.scope.clone()
    } else {
        Some(client.scopes.join(" "))
    };

    let state = random_string(43);
    let verifier = random_string(64);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(verifier.as_bytes()));
    let mut auth_url = auth.authorization_endpoint.clone();
    {
        let mut query = auth_url.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", &registered.client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("resource", &auth.resource);
        if let Some(scope) = &scope {
            query.append_pair("scope", scope);
        }
    }
    Ok(PendingLogin {
        auth_url: auth_url.into(),
        listener,
        exchange: Exchange {
            http,
            store: TokenStore::new(auth_dir),
            login: StoredLogin {
                server_url: server_url.to_string(),
                resource: auth.resource,
                token_endpoint: auth.token_endpoint.into(),
                client_id: registered.client_id,
                client_secret: registered.client_secret,
                basic_auth: registered.basic_auth,
                ..StoredLogin::default()
            },
            state,
            verifier,
            redirect_uri,
            issuer: auth.issuer,
        },
    })
}

impl PendingLogin {
    /// Waits for the browser to come back, then stores the tokens.
    pub async fn finish(self) -> anyhow::Result<()> {
        let Exchange {
            http,
            store,
            mut login,
            state,
            verifier,
            redirect_uri,
            issuer,
        } = self.exchange;
        let reply = self.listener.wait(&state).await?;
        if let (Some(expected), Some(returned)) = (&issuer, &reply.issuer) {
            anyhow::ensure!(
                expected == returned,
                "the sign-in came back from a different authorization server"
            );
        }
        let tokens = login
            .request_tokens(
                &http,
                &[
                    ("grant_type", "authorization_code"),
                    ("code", &reply.code),
                    ("redirect_uri", &redirect_uri),
                    ("code_verifier", &verifier),
                ],
            )
            .await?;
        login.apply(tokens, now_secs());
        store.save(&login)
    }
}

struct RegisteredClient {
    client_id: String,
    client_secret: Option<String>,
    basic_auth: bool,
}

async fn register_client(
    http: &reqwest::Client,
    auth: &AuthServer,
    config: &OauthClientConfig,
    redirect_uri: &str,
) -> anyhow::Result<RegisteredClient> {
    let supports = |method: &str| auth.token_auth_methods.iter().any(|m| m == method);
    if let Some(client_id) = &config.client_id {
        return Ok(RegisteredClient {
            client_id: client_id.clone(),
            client_secret: config.client_secret.clone(),
            // The default when an authorization server lists no methods.
            basic_auth: auth.token_auth_methods.is_empty() || supports("client_secret_basic"),
        });
    }
    let endpoint = auth.registration_endpoint.clone().ok_or_else(|| {
        anyhow::anyhow!(
            "this server does not register apps by itself. Create an OAuth app with it and set \
             \"oauth\": {{\"clientId\": ..., \"callbackPort\": ...}} on the server entry, or use a \
             token in \"headers\""
        )
    })?;
    let method = if auth.token_auth_methods.is_empty() || supports("none") {
        "none"
    } else if supports("client_secret_post") {
        "client_secret_post"
    } else {
        "client_secret_basic"
    };
    let response = http
        .post(endpoint)
        .json(&serde_json::json!({
            "client_name": "Roder",
            "redirect_uris": [redirect_uri],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": method,
        }))
        .send()
        .await?;
    let status = response.status();
    let body = response.text().await?;
    anyhow::ensure!(
        status.is_success(),
        "the authorization server refused to register Roder: HTTP {status}: {}",
        crate::client::truncate(body.trim(), 300)
    );
    #[derive(Deserialize)]
    struct Registration {
        client_id: String,
        client_secret: Option<String>,
        token_endpoint_auth_method: Option<String>,
    }
    let registration: Registration = serde_json::from_str(&body)?;
    let method = registration
        .token_endpoint_auth_method
        .as_deref()
        .unwrap_or(method);
    Ok(RegisteredClient {
        client_id: registration.client_id,
        client_secret: registration.client_secret.filter(|_| method != "none"),
        basic_auth: method == "client_secret_basic",
    })
}

fn random_string(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut rng = rand::rng();
    (0..len)
        .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
        .collect()
}
