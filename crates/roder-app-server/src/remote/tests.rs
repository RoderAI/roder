use super::auth::{RemoteAuthBackoff, request_supports_remote_protocol};
use super::*;
use tokio_tungstenite::tungstenite::http::Request;

#[test]
fn remote_auth_accepts_header_and_rejects_wrong_token() {
    let token = RemoteToken::new("secret-token".to_string()).unwrap();
    let auth = RemoteAuth::enabled(&token);
    let ok = Request::builder()
        .uri("ws://127.0.0.1")
        .header("Authorization", "Bearer secret-token")
        .body(())
        .unwrap();
    let bad = Request::builder()
        .uri("ws://127.0.0.1")
        .header("Authorization", "Bearer wrong-token")
        .body(())
        .unwrap();
    assert!(auth.verify_request(&ok));
    assert!(!auth.verify_request(&bad));
    assert_eq!(auth.token_preview(), "secr...oken");
}

#[test]
fn local_websocket_auth_disabled_accepts_missing_and_wrong_token() {
    let auth = RemoteAuth::disabled();
    let missing = Request::builder().uri("ws://127.0.0.1").body(()).unwrap();
    let wrong = Request::builder()
        .uri("ws://127.0.0.1")
        .header("Authorization", "Bearer wrong-token")
        .body(())
        .unwrap();

    assert!(auth.verify_request(&missing));
    assert!(auth.verify_request(&wrong));
    assert_eq!(auth.token_preview(), "");
}

#[test]
fn remote_auth_accepts_subprotocol_bearer() {
    let token = RemoteToken::new("secret-token".to_string()).unwrap();
    let auth = RemoteAuth::enabled(&token);
    let request = Request::builder()
        .uri("ws://127.0.0.1")
        .header(
            "Sec-WebSocket-Protocol",
            "roder.remote.v1, bearer.secret-token",
        )
        .body(())
        .unwrap();
    assert!(auth.verify_request(&request));
    assert!(request_supports_remote_protocol(&request));
}

#[test]
fn remote_auth_accepts_valid_bearer_from_any_origin() {
    let token = RemoteToken::new("secret-token".to_string()).unwrap();
    let auth = RemoteAuth::enabled(&token);
    let request = Request::builder()
        .uri("ws://127.0.0.1")
        .header("Origin", "app://obsidian.md")
        .header(
            "Sec-WebSocket-Protocol",
            "roder.remote.v1, bearer.secret-token",
        )
        .body(())
        .unwrap();

    assert!(auth.verify_request(&request));
    assert!(request_supports_remote_protocol(&request));
}

#[test]
fn remote_auth_rejects_expired_token_with_fake_clock() {
    let token = RemoteToken::new("secret-token".to_string()).unwrap();
    let expires_at = OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(60);
    let auth = RemoteAuth::enabled_until(&token, Some(expires_at));
    let request = Request::builder()
        .uri("ws://127.0.0.1")
        .header("Authorization", "Bearer secret-token")
        .body(())
        .unwrap();

    assert!(auth.verify_request_at(
        &request,
        OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(59)
    ));
    assert!(!auth.verify_request_at(
        &request,
        OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(60)
    ));
}

#[test]
fn remote_auth_backoff_adds_retry_after_after_repeated_failures_and_resets() {
    let backoff = RemoteAuthBackoff::default();

    assert_eq!(backoff.record_failure("127.0.0.1:1234"), None);
    assert_eq!(backoff.record_failure("127.0.0.1:1234"), None);
    assert_eq!(backoff.record_failure("127.0.0.1:1234"), Some(1));
    assert_eq!(backoff.record_failure("127.0.0.1:1234"), Some(2));
    assert_eq!(backoff.record_failure("127.0.0.1:1234"), Some(4));

    backoff.reset("127.0.0.1:1234");
    assert_eq!(backoff.record_failure("127.0.0.1:1234"), None);
}

#[test]
fn pairing_link_does_not_put_token_in_websocket_query() {
    let payload = pairing_payload("ws://127.0.0.1:1234".to_string(), "secret-token", None);
    assert_eq!(payload.url, "ws://127.0.0.1:1234");
    assert!(!payload.url.contains("secret-token"));
    let link = pairing_deep_link(&payload).unwrap();
    assert!(link.starts_with("roder://connect?payload="));
    assert_eq!(payload.kind, REMOTE_PROTOCOL);
    assert_eq!(payload.name, "Roder Go");
    assert_eq!(payload.subprotocols[0], REMOTE_PROTOCOL);
}

#[test]
fn pairing_web_url_carries_decodable_endpoint_and_token_in_fragment() {
    use base64::Engine;

    let addr: SocketAddr = "127.0.0.1:4545".parse().unwrap();
    let url = pairing_web_url(addr, "secret-token");

    let prefix = "http://127.0.0.1:4545/pair#roder-pair=";
    assert!(url.starts_with(prefix), "unexpected url: {url}");

    let encoded = url.strip_prefix(prefix).unwrap();
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded)
        .expect("base64url payload");
    let value: serde_json::Value = serde_json::from_slice(&decoded).expect("json payload");
    assert_eq!(value["endpoint"], "ws://127.0.0.1:4545");
    assert_eq!(value["token"], "secret-token");
}

#[test]
fn terminal_pairing_renders_qr_and_roder_link() {
    let handle = RemoteServerHandle {
        listen_addr: "127.0.0.1:1234".parse().unwrap(),
        connect_urls: vec!["ws://127.0.0.1:1234".to_string()],
        token_preview: "secr...oken".to_string(),
        pairing_url: "roder://connect?payload=test".to_string(),
        pair_url: "http://127.0.0.1:1234/pair#roder-pair=test".to_string(),
    };
    let rendered = render_terminal_pairing(&handle);
    assert!(rendered.contains("Remote app-server listening"));
    assert!(rendered.contains("roder://connect?payload=test"));
    assert!(rendered.contains("█"));
}
