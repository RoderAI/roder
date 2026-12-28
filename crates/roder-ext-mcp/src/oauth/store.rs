//! Stored logins: one private file per server URL.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct StoredLogin {
    pub server_url: String,
    pub resource: String,
    pub token_endpoint: String,
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// Send the client secret in the `Authorization` header, not the form.
    #[serde(default)]
    pub basic_auth: bool,
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Unix time in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
}

#[derive(Deserialize)]
pub(super) struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

/// The authorization server answered and said no: the login is no longer good.
#[derive(Debug)]
pub(super) struct GrantRefused(String);

impl std::fmt::Display for GrantRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the authorization server refused the sign-in: {}",
            self.0
        )
    }
}

impl std::error::Error for GrantRefused {}

impl StoredLogin {
    pub async fn request_tokens(
        &self,
        http: &reqwest::Client,
        grant: &[(&str, &str)],
    ) -> anyhow::Result<TokenResponse> {
        let mut form = grant.to_vec();
        form.push(("resource", &self.resource));
        let mut request = http
            .post(&self.token_endpoint)
            .header("Accept", "application/json");
        match &self.client_secret {
            Some(secret) if self.basic_auth => {
                request = request.basic_auth(&self.client_id, Some(secret));
            }
            secret => {
                form.push(("client_id", &self.client_id));
                if let Some(secret) = secret {
                    form.push(("client_secret", secret));
                }
            }
        }
        let response = request.form(&form).send().await?;
        let status = response.status();
        let body = response.text().await?;
        if status.is_client_error() {
            #[derive(Deserialize)]
            struct Refusal {
                error: String,
                error_description: Option<String>,
            }
            let reason = serde_json::from_str::<Refusal>(&body)
                .map(|refusal| refusal.error_description.unwrap_or(refusal.error))
                .unwrap_or_else(|_| format!("HTTP {status}"));
            return Err(GrantRefused(reason).into());
        }
        // The body can hold tokens, so it never goes into an error.
        anyhow::ensure!(status.is_success(), "token request failed: HTTP {status}");
        serde_json::from_str(&body)
            .map_err(|_| anyhow::anyhow!("the authorization server sent no usable token"))
    }

    pub fn apply(&mut self, tokens: TokenResponse, now: u64) {
        self.access_token = tokens.access_token;
        // A refresh may keep the old refresh token by not sending one.
        if tokens.refresh_token.is_some() {
            self.refresh_token = tokens.refresh_token;
        }
        self.expires_at = tokens.expires_in.map(|seconds| now.saturating_add(seconds));
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TokenStore {
    dir: PathBuf,
}

impl TokenStore {
    /// `auth_dir` is Roder's sign-in folder.
    pub fn new(auth_dir: &Path) -> Self {
        Self {
            dir: auth_dir.join("mcp"),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self, server_url: &str) -> PathBuf {
        let name = &sha256_hex(server_url.as_bytes())[..32];
        self.dir.join(format!("{name}.json"))
    }

    pub(super) fn load(&self, server_url: &str) -> Option<StoredLogin> {
        let raw = std::fs::read(self.file(server_url)).ok()?;
        serde_json::from_slice::<StoredLogin>(&raw)
            .ok()
            .filter(|login| login.server_url == server_url)
    }

    pub fn has_login(&self, server_url: &str) -> bool {
        self.load(server_url).is_some()
    }

    pub(super) fn save(&self, login: &StoredLogin) -> anyhow::Result<()> {
        write_private(
            &self.file(&login.server_url),
            &serde_json::to_vec_pretty(login)?,
        )
    }

    pub fn delete(&self, server_url: &str) -> anyhow::Result<()> {
        match std::fs::remove_file(self.file(server_url)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

/// Replaces `path` in one step with a file only this user can read.
pub(crate) fn write_private(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    // Follow a symlinked config file rather than replace the link.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("{} has no folder", path.display()))?;
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(contents)?;
    file.write_all(b"\n")?;
    file.persist(&path)?;
    Ok(())
}

pub(super) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
