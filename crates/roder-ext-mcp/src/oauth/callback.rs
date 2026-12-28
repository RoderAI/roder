//! The address on this machine the browser returns to after a sign-in.

use std::time::Duration;

use anyhow::Context;
use reqwest::Url;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST_BYTES: usize = 16 * 1024;

pub(super) struct CallbackListener {
    v4: TcpListener,
    /// Browsers may resolve `localhost` to `::1` first.
    v6: Option<TcpListener>,
    port: u16,
}

pub(super) struct CallbackReply {
    pub code: String,
    pub issuer: Option<String>,
}

impl CallbackListener {
    pub async fn bind(port: u16) -> anyhow::Result<Self> {
        let v4 = TcpListener::bind(("127.0.0.1", port))
            .await
            .with_context(|| format!("listen for the sign-in on port {port}"))?;
        let port = v4.local_addr()?.port();
        let v6 = TcpListener::bind(("::1", port)).await.ok();
        Ok(Self { v4, v6, port })
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://localhost:{}/callback", self.port)
    }

    /// Waits for the reply carrying `state`. Anything else that connects, such
    /// as a favicon request or another page guessing the port, is turned away.
    pub async fn wait(self, state: &str) -> anyhow::Result<CallbackReply> {
        tokio::time::timeout(LOGIN_TIMEOUT, async {
            loop {
                let stream = match &self.v6 {
                    Some(v6) => tokio::select! {
                        accepted = self.v4.accept() => accepted,
                        accepted = v6.accept() => accepted,
                    },
                    None => self.v4.accept().await,
                };
                let Ok((mut stream, _)) = stream else {
                    continue;
                };
                let request =
                    tokio::time::timeout(REQUEST_TIMEOUT, read_request(&mut stream)).await;
                let reply = request
                    .ok()
                    .flatten()
                    .and_then(|target| parse_callback(&target, state));
                let (status, message) = match &reply {
                    Some(Ok(_)) => (
                        "200 OK",
                        "Signed in. You can close this tab and return to Roder.",
                    ),
                    Some(Err(_)) => (
                        "200 OK",
                        "Sign-in did not finish. Return to Roder for details.",
                    ),
                    None => ("404 Not Found", "Not found."),
                };
                respond(&mut stream, status, message).await;
                if let Some(reply) = reply {
                    return reply;
                }
            }
        })
        .await
        .map_err(|_| anyhow::anyhow!("the sign-in was not finished within 10 minutes"))?
    }
}

/// The request target of a GET, such as `/callback?code=...`.
async fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut request = Vec::new();
    let mut chunk = [0u8; 2048];
    while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 || request.len() > MAX_REQUEST_BYTES {
            return None;
        }
        request.extend_from_slice(&chunk[..read]);
    }
    let head = String::from_utf8_lossy(&request);
    let mut words = head.lines().next()?.split(' ');
    (words.next()? == "GET").then_some(())?;
    words.next().map(str::to_string)
}

fn parse_callback(target: &str, state: &str) -> Option<anyhow::Result<CallbackReply>> {
    let url = Url::parse("http://localhost").ok()?.join(target).ok()?;
    let param = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if url.path() != "/callback" || param("state").as_deref() != Some(state) {
        return None;
    }
    if let Some(error) = param("error") {
        let detail = param("error_description").unwrap_or(error);
        return Some(Err(anyhow::anyhow!(
            "the server refused the sign-in: {detail}"
        )));
    }
    let code = param("code")?;
    Some(Ok(CallbackReply {
        code,
        issuer: param("iss"),
    }))
}

async fn respond(stream: &mut TcpStream, status: &str, message: &str) {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Roder</title>\
         <body style=\"font:16px system-ui;margin:4rem\">{message}"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_callback_with_the_right_state_counts() {
        let reply = parse_callback("/callback?code=a%2Bb&state=s&iss=https%3A%2F%2Fi", "s");
        let reply = reply.unwrap().unwrap();
        assert_eq!(reply.code, "a+b");
        assert_eq!(reply.issuer.as_deref(), Some("https://i"));

        assert!(parse_callback("/callback?code=a&state=other", "s").is_none());
        assert!(parse_callback("/callback?error=access_denied", "s").is_none());
        assert!(parse_callback("/favicon.ico?state=s&code=a", "s").is_none());

        let denied = parse_callback("/callback?error=access_denied&state=s", "s");
        assert!(denied.unwrap().is_err());
    }
}
