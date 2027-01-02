use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::in_dir(dir.path().join("auth"));
    (dir, store)
}

fn tokens(access: &str, refresh: &str, expires_in: i64) -> Tokens {
    Tokens {
        access: access.into(),
        refresh: refresh.into(),
        expires: now_millis() + expires_in * 1000,
        email: "pz@example.com".into(),
        ..Tokens::default()
    }
}

#[cfg(unix)]
#[test]
fn the_sign_in_file_is_private_and_older_ones_are_tightened() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, store) = store();
    let mode = || {
        std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    store.save(tokens("a", "r", 3600)).unwrap();
    assert_eq!(mode(), 0o600);

    std::fs::set_permissions(store.path(), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(store.load().unwrap().access, "a");
    assert_eq!(mode(), 0o600);
}

#[tokio::test]
async fn simultaneous_refreshes_spend_the_refresh_token_once() {
    let (_dir, store) = store();
    store.save(tokens("old", "single-use", 0)).unwrap();
    let calls = AtomicUsize::new(0);
    let renewal = || {
        renew(&store, is_current, |refresh| {
            calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(refresh, "single-use");
            async {
                tokio::time::sleep(Duration::from_millis(120)).await;
                let mut new = tokens("new", "next", 3600);
                new.email.clear();
                Ok(new)
            }
        })
    };
    let (a, b, c) = tokio::join!(renewal(), renewal(), renewal());
    for access in [a, b, c] {
        assert_eq!(access.unwrap(), "new");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let saved = store.load().unwrap();
    assert_eq!(saved.refresh, "next");
    assert_eq!(saved.email, "pz@example.com");
}

#[tokio::test]
async fn a_failed_refresh_keeps_the_sign_in() {
    let (_dir, store) = store();
    store.save(tokens("old", "keep", 0)).unwrap();
    renew(&store, is_current, |_| async { anyhow::bail!("offline") })
        .await
        .unwrap_err();
    assert_eq!(store.load().unwrap().refresh, "keep");
}

fn grok_build_session(json: serde_json::Value) -> Session {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("auth.json");
    std::fs::write(&path, json.to_string()).unwrap();
    grok_build::read(&path)
}

fn entry(issuer: &str, expires_at: &str) -> serde_json::Value {
    serde_json::json!({
        "key": "session-token",
        "auth_mode": "oidc",
        "email": "pz@example.com",
        "refresh_token": "theirs",
        "expires_at": expires_at,
        "oidc_issuer": issuer,
    })
}

#[test]
fn grok_build_sessions_are_used_only_when_xai_issued_and_current() {
    let xai = entry(ISSUER, "2999-01-01T00:00:00.123456Z");
    let cursor = entry("https://cursor.com", "2999-01-01T00:00:00Z");
    assert_eq!(
        grok_build_session(serde_json::json!({"cursor::session": cursor, "xai": xai})),
        Session::Ready {
            access: "session-token".into(),
            email: "pz@example.com".into(),
        }
    );
    assert_eq!(
        grok_build_session(serde_json::json!({"cursor::session": cursor})),
        Session::NotXai
    );
    let mut older = entry(ISSUER, "2998-01-01T00:00:00Z");
    older["key"] = "older".into();
    assert!(matches!(
        grok_build_session(serde_json::json!({"a": older, "b": xai, "c": older})),
        Session::Ready { access, .. } if access == "session-token"
    ));
    let expired = entry(ISSUER, "2020-01-01T00:00:00Z");
    assert_eq!(
        grok_build_session(serde_json::json!({"cursor::session": cursor, "xai": expired})),
        Session::Expired
    );
    let api_key = serde_json::json!({"key": "xai-key", "auth_mode": "api_key"});
    assert_eq!(
        grok_build_session(serde_json::json!({"xai::api_key": api_key})),
        Session::Missing
    );
    assert_eq!(grok_build_session(serde_json::json!([])), Session::Missing);
}

#[test]
fn discovery_validation_rejects_non_xai_endpoints() {
    let discovery = |token_endpoint: &str| DiscoveryDocument {
        issuer: ISSUER.to_string(),
        token_endpoint: token_endpoint.to_string(),
        device_authorization_endpoint: None,
    };
    validate_discovery(&discovery("https://auth.x.ai/oauth2/token")).unwrap();
    for (endpoint, problem) in [
        ("https://example.com/oauth2/token", "x.ai"),
        ("http://auth.x.ai/oauth2/token", "https"),
    ] {
        let error = validate_discovery(&discovery(endpoint)).unwrap_err();
        assert!(error.to_string().contains(problem), "{endpoint}: {error}");
    }
}

#[test]
fn token_response_parses_and_extracts_email_claim() {
    let payload =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"email":"pz@example.com"}"#);
    let id_token = format!("header.{payload}.sig");
    let tokens = tokens_from_response(TokenResponse {
        id_token: id_token.clone(),
        access_token: "access".to_string(),
        refresh_token: "refresh".to_string(),
        expires_in: 60,
        token_type: "Bearer".to_string(),
    })
    .unwrap();

    assert_eq!(tokens.access, "access");
    assert_eq!(tokens.refresh, "refresh");
    assert_eq!(tokens.id_token, id_token);
    assert_eq!(tokens.email, "pz@example.com");
    assert!(tokens.expires > now_millis());
}

#[test]
fn token_response_parse_error_redacts_secret_material() {
    let raw = r#"{"access_token":"secret-access","refresh_token":"secret-refresh"}{"extra":true}"#;
    let err = parse_token_response(raw).unwrap_err().to_string();

    assert!(err.contains("supergrok token response was not valid JSON"));
    assert!(err.contains("[redacted]"));
    assert!(!err.contains("secret-access"));
    assert!(!err.contains("secret-refresh"));
}
