use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Stateful fake Honcho covering every endpoint the store uses.
#[derive(Default)]
pub struct MockHoncho {
    pub messages: Vec<MockMessage>,
    pub sessions: HashMap<String, Value>,
    next_id: usize,
    pub ignore_peer_filter: bool,
}

#[derive(Clone)]
pub struct MockMessage {
    pub id: String,
    pub session_id: String,
    pub peer_id: String,
    pub content: String,
    pub metadata: Value,
}

impl MockMessage {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "content": self.content,
            "peer_id": self.peer_id,
            "session_id": self.session_id,
            "workspace_id": "ws-test",
            "metadata": self.metadata,
            "created_at": "2026-01-01T00:00:00Z",
            "token_count": 1,
        })
    }

    fn matches_filters(&self, filters: &Value) -> bool {
        if let Some(peer_filter) = filters.get("peer_id").and_then(Value::as_str)
            && self.peer_id != peer_filter
        {
            return false;
        }
        let Some(metadata_filter) = filters.get("metadata").and_then(Value::as_object) else {
            return true;
        };
        metadata_filter
            .iter()
            .all(|(key, expected)| self.metadata.get(key) == Some(expected))
    }
}

impl MockHoncho {
    fn effective_filters(&self, filters: &Value) -> Value {
        let mut filters = filters.clone();
        if self.ignore_peer_filter
            && let Some(object) = filters.as_object_mut()
        {
            object.remove("peer_id");
        }
        filters
    }

    fn handle(&mut self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        match (method, parts.as_slice()) {
            ("POST", ["v3", "workspaces"]) => (200, json!({ "id": body["id"] })),
            ("POST", ["v3", "workspaces", _, "peers"]) => (200, json!({ "id": body["id"] })),
            ("POST", ["v3", "workspaces", _, "sessions"]) => {
                let id = body["id"].as_str().unwrap_or_default().to_string();
                self.sessions
                    .entry(id.clone())
                    .or_insert_with(|| body["metadata"].clone());
                (200, json!({ "id": id }))
            }
            ("POST", ["v3", "workspaces", _, "sessions", session, "messages"]) => {
                let session = (*session).to_string();
                if !self.sessions.contains_key(&session) {
                    return (404, json!({ "error": "session not found" }));
                }
                let mut created = Vec::new();
                for message in body["messages"].as_array().cloned().unwrap_or_default() {
                    self.next_id += 1;
                    let stored = MockMessage {
                        id: format!("msg-{}", self.next_id),
                        session_id: session.clone(),
                        peer_id: message["peer_id"].as_str().unwrap_or_default().to_string(),
                        content: message["content"].as_str().unwrap_or_default().to_string(),
                        metadata: message["metadata"].clone(),
                    };
                    created.push(stored.to_json());
                    self.messages.push(stored);
                }
                (200, Value::Array(created))
            }
            (
                "GET",
                [
                    "v3",
                    "workspaces",
                    _,
                    "sessions",
                    session,
                    "messages",
                    message,
                ],
            ) => self
                .messages
                .iter()
                .find(|stored| stored.id == *message && stored.session_id == *session)
                .map(|stored| (200, stored.to_json()))
                .unwrap_or((404, json!({ "error": "message not found" }))),
            (
                "PUT",
                [
                    "v3",
                    "workspaces",
                    _,
                    "sessions",
                    session,
                    "messages",
                    message,
                ],
            ) => {
                let Some(stored) = self
                    .messages
                    .iter_mut()
                    .find(|stored| stored.id == *message && stored.session_id == *session)
                else {
                    return (404, json!({ "error": "message not found" }));
                };
                stored.metadata = body["metadata"].clone();
                (200, stored.to_json())
            }
            ("POST", ["v3", "workspaces", _, "search"]) => {
                let query = body["query"].as_str().unwrap_or_default().to_lowercase();
                let limit = body["limit"].as_u64().unwrap_or(10) as usize;
                let filters = self.effective_filters(&body["filters"]);
                let hits: Vec<Value> = self
                    .messages
                    .iter()
                    .filter(|message| message.matches_filters(&filters))
                    .filter(|message| {
                        query
                            .split_whitespace()
                            .any(|term| message.content.to_lowercase().contains(term))
                    })
                    .take(limit)
                    .map(MockMessage::to_json)
                    .collect();
                (200, Value::Array(hits))
            }
            (
                "POST",
                [
                    "v3",
                    "workspaces",
                    _,
                    "sessions",
                    session,
                    "messages",
                    "list",
                ],
            ) => {
                if !self.sessions.contains_key(*session) {
                    return (404, json!({ "error": "session not found" }));
                }
                let size = body["size"].as_u64().unwrap_or(50) as usize;
                let filters = self.effective_filters(&body["filters"]);
                let items: Vec<Value> = self
                    .messages
                    .iter()
                    .filter(|message| message.session_id == *session)
                    .filter(|message| message.matches_filters(&filters))
                    .take(size)
                    .map(MockMessage::to_json)
                    .collect();
                (
                    200,
                    json!({ "items": items, "page": 1, "size": size, "total": items.len(), "pages": 1 }),
                )
            }
            ("POST", ["v3", "workspaces", _, "sessions", "list"]) => {
                let metadata_filter = body["filters"]["metadata"].clone();
                let items: Vec<Value> = self
                    .sessions
                    .iter()
                    .filter(|(_, metadata)| {
                        metadata_filter.as_object().is_none_or(|filter| {
                            filter
                                .iter()
                                .all(|(key, expected)| metadata.get(key) == Some(expected))
                        })
                    })
                    .map(|(id, _)| json!({ "id": id }))
                    .collect();
                (
                    200,
                    json!({ "items": items, "page": 1, "size": 50, "total": items.len(), "pages": 1 }),
                )
            }
            _ => (
                404,
                json!({ "error": format!("missing route {method} {path}") }),
            ),
        }
    }
}

pub async fn spawn_mock() -> (String, Arc<Mutex<MockHoncho>>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new(Mutex::new(MockHoncho::default()));
    let server_state = state.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = Vec::new();
            let mut chunk = [0_u8; 8192];
            let (method, path, body) = loop {
                let read = socket.read(&mut chunk).await.unwrap();
                if read == 0 {
                    break (String::new(), String::new(), Value::Null);
                }
                buffer.extend_from_slice(&chunk[..read]);
                if let Some(parsed) = parse_request(&buffer) {
                    break parsed;
                }
            };
            if method.is_empty() {
                continue;
            }
            let (status, payload) = server_state.lock().unwrap().handle(&method, &path, body);
            let body = payload.to_string();
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        }
    });
    (base_url, state, server)
}

fn parse_request(buffer: &[u8]) -> Option<(String, String, Value)> {
    let text = String::from_utf8_lossy(buffer);
    let header_end = text.find("\r\n\r\n")?;
    let headers = &text[..header_end];
    let mut first = headers.lines().next().unwrap_or_default().split(' ');
    let method = first.next().unwrap_or_default().to_string();
    let path = first.next().unwrap_or_default().to_string();
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0);
    let body_bytes = &buffer[header_end + 4..];
    if body_bytes.len() < content_length {
        return None;
    }
    let body = serde_json::from_slice(&body_bytes[..content_length]).unwrap_or(Value::Null);
    Some((method, path, body))
}
