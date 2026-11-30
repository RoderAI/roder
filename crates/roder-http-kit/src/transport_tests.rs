use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::auth::HttpAuth;
use crate::shared_http_client;
use crate::transport::*;
use roder_api::provider_error::{ProviderFailure, ProviderFailureKind};
use roder_api::reliability::ReliabilityRequestPolicy;
use std::time::Duration;

#[derive(Serialize)]
struct PingReq {
    hello: &'static str,
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
struct PingResp {
    ok: bool,
}

fn fast_policy(attempts: u32) -> ReliabilityRequestPolicy {
    ReliabilityRequestPolicy {
        provider_retry_max_attempts: attempts,
        provider_retry_initial_backoff_ms: 5,
        provider_retry_backoff_factor: 1,
        ..ReliabilityRequestPolicy::default()
    }
}

#[tokio::test]
async fn post_json_retries_on_429_and_succeeds() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let server_hits = Arc::clone(&hits);

    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await.unwrap();
            let n = server_hits.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                socket
                    .write_all(
                        b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 9\r\nConnection: close\r\n\r\nrate slow",
                    )
                    .await
                    .unwrap();
            } else {
                let body = r#"{"ok":true}"#;
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            }
        }
    });

    let auth = HttpAuth::bearer("sk-secret-token");
    let policy = fast_policy(3);
    let options = HttpRequestOptions::new("demo", "ping")
        .with_auth(&auth)
        .with_policy(Some(&policy));
    let resp: PingResp = post_json(
        shared_http_client(),
        &format!("http://{addr}/ping"),
        &PingReq { hello: "world" },
        &options,
    )
    .await
    .unwrap();

    server.await.unwrap();
    assert_eq!(resp, PingResp { ok: true });
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn post_json_scrubs_auth_secret_on_non_retryable_error() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 2048];
        let _ = socket.read(&mut buf).await.unwrap();
        let body = "invalid bearer sk-top-secret-999";
        socket
            .write_all(
                format!(
                    "HTTP/1.1 401 Unauthorized\r\nx-request-id: req-42\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
    });

    let auth = HttpAuth::bearer("sk-top-secret-999");
    let policy = fast_policy(3);
    let options = HttpRequestOptions::new("demo", "auth")
        .with_auth(&auth)
        .with_policy(Some(&policy));
    let err = post_json::<_, PingResp>(
        shared_http_client(),
        &format!("http://{addr}/auth"),
        &PingReq { hello: "world" },
        &options,
    )
    .await
    .unwrap_err();

    server.await.unwrap();
    let failure = err.downcast_ref::<ProviderFailure>().unwrap();
    assert_eq!(failure.kind, ProviderFailureKind::Authentication);
    assert_eq!(failure.status, Some(401));
    assert_eq!(failure.request_id.as_deref(), Some("req-42"));
    assert!(!failure.message.contains("sk-top-secret-999"));
    assert!(failure.message.contains("<redacted>"));
}

#[tokio::test]
async fn post_sse_decodes_chunked_utf8_stream() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 2048];
        let _ = socket.read(&mut buf).await.unwrap();
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nx-request-id: sse-1\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
        // Split multi-byte UTF-8 rocket emoji across two TCP writes.
        socket
            .write_all(b"event: delta\ndata: hi \xF0\x9F")
            .await
            .unwrap();
        socket.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
        socket
            .write_all(b"\x9A\x80\n\ndata: [DONE]\n\n")
            .await
            .unwrap();
        socket.flush().await.unwrap();
    });

    let options = HttpRequestOptions::new("demo", "stream");
    let mut sse = post_sse(
        shared_http_client(),
        &format!("http://{addr}/stream"),
        &PingReq { hello: "sse" },
        &options,
    )
    .await
    .unwrap();

    assert_eq!(sse.request_id.as_deref(), Some("sse-1"));
    let first = sse.stream.next().await.unwrap().unwrap();
    assert_eq!(first.event.as_deref(), Some("delta"));
    assert_eq!(first.data, "hi 🚀");
    let done = sse.stream.next().await.unwrap().unwrap();
    assert!(done.is_done());
    assert!(sse.stream.next().await.is_none());
    server.await.unwrap();
}
