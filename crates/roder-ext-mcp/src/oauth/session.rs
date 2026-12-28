//! The stored login of one server, renewed as it expires.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::Mutex;

use super::store::{GrantRefused, StoredLogin, TokenStore, now_secs};

/// Renew this long before the token expires, so it lasts through a request.
const EXPIRY_MARGIN_SECS: u64 = 60;

#[derive(Debug)]
pub struct OauthSession {
    server_url: String,
    store: TokenStore,
    http: reqwest::Client,
    /// One renewal at a time: many servers accept a refresh token only once.
    renewing: Mutex<()>,
    rejected: AtomicBool,
}

impl OauthSession {
    pub fn new(server_url: &str, auth_dir: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            server_url: server_url.to_string(),
            store: TokenStore::new(auth_dir),
            http: super::http_client()?,
            renewing: Mutex::new(()),
            rejected: AtomicBool::new(false),
        })
    }

    /// The token to send, or `None` when the user is not signed in.
    pub(crate) async fn access_token(&self) -> anyhow::Result<Option<String>> {
        let Some(login) = self.store.load(&self.server_url) else {
            return Ok(None);
        };
        let expired = login
            .expires_at
            .is_some_and(|at| at <= now_secs() + EXPIRY_MARGIN_SECS);
        if expired && login.refresh_token.is_some() {
            return self.renew(&login.access_token).await;
        }
        Ok(Some(login.access_token))
    }

    /// Replaces the access token `old`. `None` means only a new sign-in helps.
    pub(crate) async fn renew(&self, old: &str) -> anyhow::Result<Option<String>> {
        let _renewing = self.renewing.lock().await;
        let Some(login) = self.store.load(&self.server_url) else {
            return Ok(None);
        };
        // Another request or another Roder already renewed it.
        if login.access_token != old {
            return Ok(Some(login.access_token));
        }
        let Some(refresh) = login.refresh_token.clone() else {
            self.mark_rejected();
            return Ok(None);
        };
        let tokens = login
            .request_tokens(
                &self.http,
                &[("grant_type", "refresh_token"), ("refresh_token", &refresh)],
            )
            .await;
        match tokens {
            Ok(tokens) => {
                let mut login: StoredLogin = login;
                login.apply(tokens, now_secs());
                self.store.save(&login)?;
                self.rejected.store(false, Ordering::Relaxed);
                Ok(Some(login.access_token))
            }
            Err(error) if error.is::<GrantRefused>() => {
                // Another Roder may have used this refresh token first.
                let newer = self
                    .store
                    .load(&self.server_url)
                    .map(|login| login.access_token)
                    .filter(|token| token != old);
                if newer.is_none() {
                    self.mark_rejected();
                }
                Ok(newer)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) fn mark_rejected(&self) {
        self.rejected.store(true, Ordering::Relaxed);
    }

    /// The server no longer accepts the login, though tools are still listed.
    pub(crate) fn rejected(&self) -> bool {
        self.rejected.load(Ordering::Relaxed)
    }
}
