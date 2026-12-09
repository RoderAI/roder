use std::time::Duration;

use futures::{SinkExt, StreamExt};
use roder_api::inference::InferenceEvent;
use roder_api::tool_schema::ToolNameMapper;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

use super::websocket_tests::collect;
use crate::response_websocket::{WebsocketTarget, try_websocket_stream};

type ServerSocket = WebSocketStream<tokio::net::TcpStream>;

fn target<'a>(base_url: &'a str, thread_id: &'a str, turn_id: &'a str) -> WebsocketTarget<'a> {
    WebsocketTarget {
        base_url,
        token: "fixture-key",
        headers: &[],
        thread_id,
        turn_id,
    }
}

/// Accept one connection and return it with its handshake turn-state header.
// The upstream handshake callback requires its unboxed HTTP error response.
#[allow(clippy::result_large_err)]
async fn accept(listener: &TcpListener) -> (ServerSocket, Option<String>) {
    let (socket, _) = listener.accept().await.unwrap();
    let mut header = None;
    let socket = tokio_tungstenite::accept_hdr_async(socket, |request: &Request, response| {
        header = request
            .headers()
            .get("x-codex-turn-state")
            .map(|value| value.to_str().unwrap().to_string());
        Ok::<Response, _>(response)
    })
    .await
    .unwrap();
    (socket, header)
}

/// Read one `response.create`, report `state` in a metadata event, and
/// complete it when `complete` is set. Returns the request's client metadata.
async fn serve(socket: &mut ServerSocket, state: &str, complete: Option<&str>) -> Option<Value> {
    let request: Value =
        serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
    let mut events = vec![
        json!({"type":"codex.response.metadata","headers":{"X-Codex-Turn-State":state}}),
        json!({"type":"response.output_text.delta","delta":"working"}),
    ];
    if let Some(id) = complete {
        events.push(json!({"type":"response.completed","response":{"id":id,"output":[]}}));
    }
    for event in events {
        socket
            .send(Message::Text(event.to_string().into()))
            .await
            .unwrap();
    }
    request.get("client_metadata").cloned()
}

fn push_user(body: &mut Value, text: &str) {
    body["input"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"message","role":"user","content":text}));
}

/// The Codex backend's `x-codex-turn-state` token goes back on every later
/// request of the same turn, keeps the turn's first value, and is dropped
/// when the next turn starts.
#[tokio::test]
async fn turn_state_token_is_replayed_within_a_turn_only() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = accept(&listener).await;
        let mut seen = Vec::new();
        for id in ["response1", "response2", "response3", "response4"] {
            seen.push(serve(&mut socket, &format!("state-{id}"), Some(id)).await);
        }
        seen
    });
    let mut body = json!({"model":"gpt-6-sol","input":[]});
    for (turn, text) in [
        ("turn-1", "first"),
        ("turn-1", "second"),
        ("turn-1", "third"),
        ("turn-2", "fourth"),
    ] {
        push_user(&mut body, text);
        collect(
            try_websocket_stream(
                target(&base, "sticky-thread", turn),
                &body,
                ToolNameMapper::new(),
                None,
            )
            .await
            .unwrap()
            .unwrap(),
        )
        .await;
    }
    let seen = server.await.unwrap();
    let first = Some(json!({"x-codex-turn-state": "state-response1"}));
    assert_eq!(seen[0], None, "the first request of a turn has no token");
    assert_eq!(seen[1], first);
    assert_eq!(
        seen[2], first,
        "the turn's first token is replayed, not the latest"
    );
    assert_eq!(seen[3], None, "a new turn starts without the old token");
}

/// A socket dropped mid-turn reconnects with the turn's token as a handshake
/// header and keeps sending it in `client_metadata`.
#[tokio::test]
async fn reconnect_inside_a_turn_keeps_the_token() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, first_header) = accept(&listener).await;
        let completed = serve(&mut socket, "state-a", Some("response1")).await;
        // The second request is abandoned by the client before it completes.
        let unfinished = serve(&mut socket, "state-b", None).await;
        let _ = tokio::time::timeout(Duration::from_secs(2), socket.next()).await;
        let (mut socket, reconnect_header) = accept(&listener).await;
        let after_reconnect = serve(&mut socket, "state-c", Some("response3")).await;
        (
            first_header,
            completed,
            unfinished,
            reconnect_header,
            after_reconnect,
        )
    });
    let mut body = json!({"model":"gpt-6-sol","input":[]});
    push_user(&mut body, "first");
    let thread = "reconnect-thread";
    collect(
        try_websocket_stream(
            target(&base, thread, "turn-1"),
            &body,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    push_user(&mut body, "second");
    let mut stream = try_websocket_stream(
        target(&base, thread, "turn-1"),
        &body,
        ToolNameMapper::new(),
        None,
    )
    .await
    .unwrap()
    .unwrap();
    while !matches!(
        stream.next().await.unwrap().unwrap(),
        InferenceEvent::MessageDelta(_)
    ) {}
    drop(stream);
    collect(
        try_websocket_stream(
            target(&base, thread, "turn-1"),
            &body,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    let (first_header, completed, unfinished, reconnect_header, after_reconnect) =
        server.await.unwrap();
    let token = Some(json!({"x-codex-turn-state": "state-a"}));
    assert_eq!(first_header, None);
    assert_eq!(completed, None);
    assert_eq!(unfinished, token);
    assert_eq!(reconnect_header.as_deref(), Some("state-a"));
    assert_eq!(after_reconnect, token);
}
