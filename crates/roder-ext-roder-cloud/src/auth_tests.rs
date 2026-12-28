use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

/// Answers one scripted response per connection and records each request.
pub(crate) async fn serve(responses: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let requests = seen.clone();
    tokio::spawn(async move {
        for (status, body) in responses {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let n = stream.read(&mut buf).await.unwrap();
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw).to_string();
                let length = text
                    .to_ascii_lowercase()
                    .split("content-length: ")
                    .nth(1)
                    .and_then(|rest| rest.lines().next()?.parse::<usize>().ok())
                    .unwrap_or(0);
                let body = text.split_once("\r\n\r\n").map(|(_, body)| body.len());
                if n == 0 || body.is_some_and(|len| len >= length) {
                    break;
                }
            }
            requests
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&raw).to_string());
            let kind = if body.starts_with("event:") {
                "text/event-stream"
            } else {
                "application/json"
            };
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    (url, seen)
}

fn started(code: &str) -> (u16, String) {
    let body = json!({"device_code":"secret","user_code":code,"expires_in":60,"interval":1});
    (200, body.to_string())
}

fn refused(error: &str) -> (u16, String) {
    (400, json!({ "error": error }).to_string())
}

#[tokio::test]
async fn login_opens_the_code_and_waits_for_approval() {
    let account = json!({"api_key":"roder_k","account":"a@example.com","workspace":"Personal"});
    let (url, seen) = serve(vec![
        started("BCDF-GHJK"),
        refused("authorization_pending"),
        (502, String::new()),
        (200, account.to_string()),
    ])
    .await;
    let opened = Mutex::new(String::new());
    let account = login_with(
        &url,
        |page| {
            *opened.lock().unwrap() = page.to_string();
            Ok(())
        },
        |prompt| {
            assert_eq!(prompt.code, "BCDF-GHJK");
            assert!(prompt.browser_error.is_none());
        },
    )
    .await
    .unwrap();
    assert_eq!(account.api_key, "roder_k");
    assert_eq!(
        *opened.lock().unwrap(),
        format!("{url}/connect/device?code=BCDF-GHJK")
    );
    let seen = seen.lock().unwrap();
    assert!(seen[0].starts_with("POST /v1/device/code") && seen[0].contains("Roder on "));
    assert!(seen[3].starts_with("POST /v1/device/token") && seen[3].contains("secret"));
}

#[tokio::test]
async fn login_explains_each_way_it_can_fail() {
    for (responses, expected) in [
        (vec![(404, String::new())], "not available"),
        (
            vec![started("BCDF-GHJK"), refused("access_denied")],
            "cancelled",
        ),
        (
            vec![started("BCDF-GHJK"), refused("expired_token")],
            "expired",
        ),
        (vec![started("X&next=/evil")], "invalid sign-in code"),
    ] {
        let (url, _) = serve(responses).await;
        let result = login_with(&url, |_| Ok(()), |_| ()).await;
        let error = result.err().expect(expected).to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[tokio::test]
async fn a_browser_that_does_not_open_is_reported() {
    let (url, _) = serve(vec![started("BCDF-GHJK"), refused("access_denied")]).await;
    let mut shown = None;
    let result = login_with(
        &url,
        |_| Err(std::io::Error::other("no display")),
        |prompt| shown = prompt.browser_error,
    )
    .await;
    assert!(result.is_err());
    assert_eq!(shown.as_deref(), Some("no display"));
}

#[tokio::test]
async fn revoking_a_key_that_is_gone_succeeds() {
    let (url, seen) = serve(vec![
        (204, String::new()),
        (401, String::new()),
        (500, String::new()),
    ])
    .await;
    revoke(&url, "roder_k").await.unwrap();
    revoke(&url, "roder_k").await.unwrap();
    assert!(revoke(&url, "roder_k").await.is_err());
    let first = seen.lock().unwrap()[0].to_ascii_lowercase();
    assert!(first.starts_with("delete /v1/key") && first.contains("bearer roder_k"));
}
