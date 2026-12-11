use std::collections::HashMap;
use std::sync::Mutex;

use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use tokio_tungstenite::tungstenite::handshake::server::Request;

use super::{REMOTE_PROTOCOL, RemoteToken};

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
            token_hash: Sha256::digest(token.secret().as_bytes()).to_vec(),
            token_preview: token.preview().to_owned(),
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

fn retry_after_seconds(failure_count: u32) -> Option<u64> {
    match failure_count {
        0..=2 => None,
        count => Some(1_u64 << (count - 3).min(5)),
    }
}
