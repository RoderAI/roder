use std::collections::HashMap;
use std::sync::Mutex;

use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use tokio_tungstenite::tungstenite::handshake::server::Request;

use super::REMOTE_PROTOCOL;

const TOKEN_BYTES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteToken {
    token: String,
    hash: Vec<u8>,
    preview: String,
}

impl RemoteToken {
    pub fn new(token: String) -> anyhow::Result<Self> {
        if token.trim().is_empty() {
            anyhow::bail!("remote token cannot be empty");
        }
        let hash = Sha256::digest(token.as_bytes()).to_vec();
        let preview = token_preview(&token);
        Ok(Self {
            token,
            hash,
            preview,
        })
    }

    pub fn secret(&self) -> &str {
        &self.token
    }

    pub fn preview(&self) -> &str {
        &self.preview
    }
}

#[derive(Debug, Clone)]
pub struct RemoteAuth {
    enabled: bool,
    token_hash: Vec<u8>,
    token_preview: String,
    expires_at: Option<OffsetDateTime>,
}

impl RemoteAuth {
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            token_hash: Vec::new(),
            token_preview: String::new(),
            expires_at: None,
        }
    }

    pub fn enabled(token: &RemoteToken) -> Self {
        Self::enabled_until(token, None)
    }

    pub fn enabled_until(token: &RemoteToken, expires_at: Option<OffsetDateTime>) -> Self {
        Self {
            enabled: true,
            token_hash: token.hash.clone(),
            token_preview: token.preview.clone(),
            expires_at,
        }
    }

    pub fn token_preview(&self) -> &str {
        &self.token_preview
    }

    pub fn verify_request(&self, request: &Request) -> bool {
        self.verify_request_at(request, OffsetDateTime::now_utc())
    }

    pub fn verify_request_at(&self, request: &Request, now: OffsetDateTime) -> bool {
        if !self.enabled {
            return true;
        }
        if self.expires_at.is_some_and(|expires_at| now >= expires_at) {
            return false;
        }
        let Some(token) = bearer_from_headers(request) else {
            return false;
        };
        let hash = Sha256::digest(token.as_bytes());
        constant_time_eq(&self.token_hash, hash.as_slice())
    }
}

#[derive(Debug, Default)]
pub(super) struct RemoteAuthBackoff {
    failures: Mutex<HashMap<String, u32>>,
}

impl RemoteAuthBackoff {
    pub(super) fn record_failure(&self, key: &str) -> Option<u64> {
        let mut failures = self.failures.lock().expect("remote auth backoff poisoned");
        let count = failures
            .entry(key.to_string())
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
        retry_after_seconds(*count)
    }

    pub(super) fn reset(&self, key: &str) {
        self.failures
            .lock()
            .expect("remote auth backoff poisoned")
            .remove(key);
    }
}

pub fn generate_remote_token(mut rng: impl std::io::Read) -> anyhow::Result<RemoteToken> {
    let mut bytes = [0_u8; TOKEN_BYTES];
    rng.read_exact(&mut bytes)?;
    RemoteToken::new(base64_url_no_pad(&bytes))
}

pub fn generate_remote_token_from_os() -> anyhow::Result<RemoteToken> {
    let bytes: [u8; TOKEN_BYTES] = rand::random();
    RemoteToken::new(base64_url_no_pad(&bytes))
}

fn bearer_from_headers(request: &Request) -> Option<String> {
    request
        .headers()
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(ToString::to_string)
        .or_else(|| {
            request
                .headers()
                .get("sec-websocket-protocol")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| {
                    value
                        .split(',')
                        .map(str::trim)
                        .find_map(|part| part.strip_prefix("bearer.").map(ToString::to_string))
                })
        })
}

pub(super) fn request_supports_remote_protocol(request: &Request) -> bool {
    request
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .map(str::trim)
                .any(|part| part == REMOTE_PROTOCOL)
        })
}

fn token_preview(token: &str) -> String {
    let prefix = token.chars().take(4).collect::<String>();
    let suffix = token
        .chars()
        .rev()
        .take(4)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>();
    format!("{prefix}...{suffix}")
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (left, right) in left.iter().zip(right.iter()) {
        diff |= left ^ right;
    }
    diff == 0
}

pub(super) fn base64_url_no_pad(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn retry_after_seconds(failure_count: u32) -> Option<u64> {
    match failure_count {
        0..=2 => None,
        count => Some(1_u64 << (count - 3).min(5)),
    }
}
