use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use crate::types::{WebSearchResponse, WebSearchResult, WebSearchUsage};

pub fn sample_response() -> WebSearchResponse {
    WebSearchResponse {
        provider: "parallel".to_string(),
        query: "roder web search".to_string(),
        results: vec![WebSearchResult {
            title: Some("Roder web search".to_string()),
            url: "https://example.com/roder".to_string(),
            snippet: Some("A compact result excerpt.".to_string()),
            content: Some("Longer page content.".to_string()),
            published_at: Some("2026-05-15".to_string()),
            score: Some(0.98),
            source: Some("example".to_string()),
            metadata: json!({ "rank": 1 }),
        }],
        answer: Some("Roder can normalize provider search results.".to_string()),
        usage: Some(WebSearchUsage {
            requests: Some(1),
            input_tokens: Some(12),
            output_tokens: Some(34),
            cost_usd: Some(0.001),
            provider_metadata: json!({ "plan": "test" }),
        }),
        warnings: Vec::new(),
        raw: json!({ "request_id": "req_123", "secret": "not emitted by default" }),
    }
}

#[derive(Debug, Clone)]
pub struct MockResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl MockResponse {
    pub fn json(status: u16, body: Value) -> Self {
        Self::json_with_headers(status, body, &[])
    }

    pub fn json_with_headers(status: u16, body: Value, headers: &[(&str, &str)]) -> Self {
        Self {
            status,
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            body: body.to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CapturedRequest {
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Debug)]
pub struct MockSearchServer {
    address: SocketAddr,
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
}

impl MockSearchServer {
    pub async fn start(responses: Vec<MockResponse>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let responses = Arc::new(Mutex::new(VecDeque::from(responses)));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let server_responses = responses.clone();
        let server_requests = requests.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let responses = server_responses.clone();
                let requests = server_requests.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0; 8192];
                    let mut read = 0;
                    loop {
                        let Ok(n) = stream.read(&mut buffer[read..]).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        read += n;
                        if find_header_end(&buffer[..read]).is_some() {
                            break;
                        }
                        if read == buffer.len() {
                            buffer.resize(buffer.len() * 2, 0);
                        }
                    }
                    let header_end = find_header_end(&buffer[..read]).unwrap();
                    let headers_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
                    let content_length = parse_content_length(&headers_text);
                    while read < header_end + 4 + content_length {
                        if read == buffer.len() {
                            buffer.resize(buffer.len() * 2, 0);
                        }
                        let Ok(n) = stream.read(&mut buffer[read..]).await else {
                            break;
                        };
                        if n == 0 {
                            break;
                        }
                        read += n;
                    }
                    let body_start = header_end + 4;
                    let body = String::from_utf8_lossy(
                        &buffer[body_start..(body_start + content_length).min(read)],
                    )
                    .to_string();
                    requests.lock().await.push(CapturedRequest {
                        headers: parse_headers(&headers_text),
                        body,
                    });
                    let response = responses.lock().await.pop_front().unwrap_or_else(|| {
                        MockResponse::json(500, json!({ "message": "no mock response queued" }))
                    });
                    let mut raw = format!(
                        "HTTP/1.1 {} {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
                        response.status,
                        if response.status == 200 {
                            "OK"
                        } else {
                            "Error"
                        },
                        response.body.len()
                    );
                    for (name, value) in &response.headers {
                        raw.push_str(&format!("{name}: {value}\r\n"));
                    }
                    raw.push_str("\r\n");
                    raw.push_str(&response.body);
                    let _ = stream.write_all(raw.as_bytes()).await;
                });
            }
        });

        Self { address, requests }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.address)
    }

    pub async fn requests(&self) -> Vec<CapturedRequest> {
        self.requests.lock().await.clone()
    }

    pub async fn json_body(&self, index: usize) -> Value {
        let requests = self.requests.lock().await;
        serde_json::from_str(&requests[index].body).unwrap()
    }
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn parse_content_length(headers: &str) -> usize {
    headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().ok())
                .flatten()
        })
        .unwrap_or_default()
}

fn parse_headers(headers: &str) -> Vec<(String, String)> {
    headers
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.to_string(), value.trim().to_string()))
        })
        .collect()
}
