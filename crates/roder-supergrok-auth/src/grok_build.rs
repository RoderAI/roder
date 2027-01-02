//! The sign-in of xAI's own Grok Build CLI, read but never changed.
//!
//! Its refresh token is single use. Spending it here would sign Grok Build
//! out, so an expired session is left for Grok Build to renew.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::{ISSUER, REFRESH_EXPIRY_SKEW_MILLIS, now_millis};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Session {
    Ready {
        access: String,
        email: String,
    },
    Expired,
    /// Signed in through another company, such as Cursor. The xAI API does
    /// not accept those tokens.
    NotXai,
    Missing,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    key: String,
    #[serde(default)]
    auth_mode: String,
    email: Option<String>,
    expires_at: Option<String>,
    oidc_issuer: Option<String>,
}

pub(crate) fn session() -> Session {
    auth_path().map_or(Session::Missing, |path| read(&path))
}

/// Where Grok Build keeps its sign-in, following its own overrides.
fn auth_path() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(path) = set("GROK_AUTH_PATH") {
        return Some(path.into());
    }
    let home = set("GROK_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(dirs::home_dir()?.join(".grok")))?;
    Some(home.join("auth.json"))
}

/// Another program owns this file, so anything unreadable counts as no session.
pub(crate) fn read(path: &Path) -> Session {
    let Some(entries) = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&text).ok())
    else {
        return Session::Missing;
    };
    let mut found = Session::Missing;
    let mut latest = None;
    for entry in entries
        .into_values()
        .filter_map(|value| serde_json::from_value::<Entry>(value).ok())
        .filter(|entry| entry.auth_mode != "api_key" && !entry.key.trim().is_empty())
    {
        if entry.oidc_issuer.as_deref() != Some(ISSUER) {
            if found == Session::Missing {
                found = Session::NotXai;
            }
            continue;
        }
        // A session without a readable expiry is tried; xAI decides.
        let expires = entry
            .expires_at
            .and_then(|at| OffsetDateTime::parse(&at, &Rfc3339).ok())
            .map_or(i64::MAX, |at| at.unix_timestamp().saturating_mul(1000));
        if expires <= now_millis() + REFRESH_EXPIRY_SKEW_MILLIS {
            if latest.is_none() {
                found = Session::Expired;
            }
        } else if latest.is_none_or(|latest| expires > latest) {
            latest = Some(expires);
            found = Session::Ready {
                access: entry.key.trim().to_string(),
                email: entry.email.unwrap_or_default(),
            };
        }
    }
    found
}
