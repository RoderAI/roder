use std::time::Duration;

use futures::{SinkExt, StreamExt};
use roder_api::inference::InferenceEvent;
use roder_api::tool_schema::ToolNameMapper;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::websocket_tests::collect;
use crate::client_search::{ClientToolSearchContext, client_search_definitions};
use crate::request_mapping::{RequestMappingOptions, map_request_with_options};
use crate::response_websocket::try_websocket_stream;

// The upstream handshake callback requires its unboxed HTTP error response.
#[allow(clippy::result_large_err)]
#[tokio::test]
async fn websocket_reuses_connection_and_sends_verified_delta() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let call = json!({"type":"function_call","id":"fc1","call_id":"call1","name":"read_file","arguments":"{}"});
    let server_call = call.clone();
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_hdr_async(
            socket,
            |request: &tokio_tungstenite::tungstenite::handshake::server::Request, response| {
                assert_eq!(request.headers()["authorization"], "Bearer fixture-key");
                assert_eq!(
                    request.headers()["openai-beta"],
                    "responses_websockets=2026-02-06"
                );
                assert_eq!(request.headers()["session_id"], "ws-thread");
                Ok(response)
            },
        )
        .await
        .unwrap();
        let first: Value =
            serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(first["type"], "response.create");
        assert!(first.get("previous_response_id").is_none());
        socket
            .send(Message::Text(
                json!({"type":"response.output_item.done","item":server_call})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        socket.send(Message::Text(json!({"type":"response.completed","response":{"id":"response1","output":[server_call]}}).to_string().into())).await.unwrap();
        let second: Value =
            serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(second["previous_response_id"], "response1");
        assert_eq!(second["input"].as_array().unwrap().len(), 1);
        assert_eq!(second["input"][0]["type"], "function_call_output");
        socket
            .send(Message::Text(
                json!({"type":"response.completed","response":{"id":"response2","output":[]}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
    });
    let body = json!({"model":"gpt-6-sol","stream":true,"input":[],"tools":[]});
    let events = collect(
        try_websocket_stream(
            &base,
            "fixture-key",
            &[],
            "ws-thread",
            &body,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InferenceEvent::ToolCallCompleted(_)))
            .count(),
        1
    );
    let mut next = body;
    next["input"].as_array_mut().unwrap().extend([
        call,
        json!({"type":"function_call_output","call_id":"call1","output":"ok"}),
    ]);
    let events = collect(
        try_websocket_stream(
            &base,
            "fixture-key",
            &[],
            "ws-thread",
            &next,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    assert!(events.iter().any(|event| matches!(
        event,
        InferenceEvent::ProviderMetadata(metadata)
            if metadata["connection_reused"] == true && metadata["incremental"] == true
    )));
    server.await.unwrap();
}

#[tokio::test]
async fn dropping_unfinished_websocket_invalidates_connection_and_continuation() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        socket.next().await.unwrap().unwrap();
        socket
            .send(Message::Text(
                json!({"type":"response.output_text.delta","delta":"unfinished"})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let _ = tokio::time::timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap();
        let (next, _) = listener.accept().await.unwrap();
        let mut next = tokio_tungstenite::accept_async(next).await.unwrap();
        let request: Value =
            serde_json::from_str(next.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert!(request.get("previous_response_id").is_none());
        next.send(Message::Text(
            json!({"type":"response.completed","response":{"id":"fresh","output":[]}})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    });
    let body = json!({"model":"gpt-6-sol","input":[]});
    let mut stream = try_websocket_stream(
        &base,
        "fixture-key",
        &[],
        "drop-thread",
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
            &base,
            "fixture-key",
            &[],
            "drop-thread",
            &body,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    server.await.unwrap();
}

#[tokio::test]
async fn websocket_client_search_returns_loadable_schema_then_completes_once() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        socket.next().await.unwrap().unwrap();
        let search = json!({"type":"tool_search_call","id":"search1","call_id":"search-call1","execution":"client","arguments":{"query":"echo","limit":1},"status":"completed"});
        socket.send(Message::Text(json!({"type":"response.completed","response":{"id":"search-response","output":[search]}}).to_string().into())).await.unwrap();
        let next: Value =
            serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(next["previous_response_id"], "search-response");
        assert_eq!(next["input"].as_array().unwrap().len(), 1);
        assert_eq!(next["input"][0]["call_id"], "search-call1");
        assert_eq!(next["input"][0]["tools"][0]["parameters"]["type"], "object");
        assert!(next["input"][0]["tools"][0].get("defer_loading").is_none());
        socket
            .send(Message::Text(
                json!({"type":"response.completed","response":{"id":"done","output":[]}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
    });
    let mut request = super::request();
    request.runtime.tool_search = roder_api::inference::ToolSearchConfig::provider_native();
    let (body, map) = map_request_with_options(&request, RequestMappingOptions::default());
    let ctx = ClientToolSearchContext {
        base_url: base.clone(),
        api_key: "fixture-key".into(),
        headers: vec![],
        extra_header: None,
        body: body.clone(),
        policy: None,
        definitions: client_search_definitions(&body, &map),
        catalog: roder_api::tool_search_catalog::ToolSearchCatalog::build(
            &request.tools,
            &request.runtime.tool_search,
        ),
    };
    let events = collect(
        try_websocket_stream(
            &base,
            "fixture-key",
            &[],
            "search-thread",
            &body,
            map,
            Some(ctx),
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InferenceEvent::Completed(_)))
            .count(),
        1
    );
    assert!(events.iter().any(|event| matches!(
        event,
        InferenceEvent::OutputItemCompleted(item) if item["type"] == "tool_search_output"
    )));
    server.await.unwrap();
}

#[tokio::test]
async fn missing_previous_response_repairs_once_with_full_request() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        socket.next().await.unwrap().unwrap();
        socket
            .send(Message::Text(
                json!({"type":"response.completed","response":{"id":"gone","output":[]}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let delta: Value =
            serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(delta["previous_response_id"], "gone");
        socket.send(Message::Text(json!({"type":"error","error":{"code":"previous_response_not_found","message":"expired"}}).to_string().into())).await.unwrap();
        let repaired: Value =
            serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert!(repaired.get("previous_response_id").is_none());
        assert_eq!(repaired["input"].as_array().unwrap().len(), 2);
        socket
            .send(Message::Text(
                json!({"type":"response.completed","response":{"id":"repaired","output":[]}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
    });
    let body =
        json!({"model":"gpt-6-sol","input":[{"type":"message","role":"user","content":"first"}]});
    collect(
        try_websocket_stream(
            &base,
            "fixture-key",
            &[],
            "repair-thread",
            &body,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    let mut next = body;
    next["input"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"message","role":"user","content":"second"}));
    collect(
        try_websocket_stream(
            &base,
            "fixture-key",
            &[],
            "repair-thread",
            &next,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    server.await.unwrap();
}

#[tokio::test]
async fn invalid_previous_response_message_and_socket_close_reconnects_and_recovers() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        socket.next().await.unwrap().unwrap();
        socket
            .send(Message::Text(
                json!({"type":"response.completed","response":{"id":"gone-2","output":[]}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let delta: Value =
            serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(delta["previous_response_id"], "gone-2");
        socket
            .send(Message::Text(
                json!({"type":"error","error":{"code":"invalid_request_error","message":"Invalid previous_response_id."}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let _ = socket.close(None).await;

        let (fresh, _) = listener.accept().await.unwrap();
        let mut fresh = tokio_tungstenite::accept_async(fresh).await.unwrap();
        let repaired: Value =
            serde_json::from_str(fresh.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert!(repaired.get("previous_response_id").is_none());
        assert_eq!(repaired["input"].as_array().unwrap().len(), 2);
        fresh
            .send(Message::Text(
                json!({"type":"response.completed","response":{"id":"repaired-2","output":[]}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
    });
    let body =
        json!({"model":"gpt-6-sol","input":[{"type":"message","role":"user","content":"first"}]});
    collect(
        try_websocket_stream(
            &base,
            "fixture-key",
            &[],
            "repair-close-thread",
            &body,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    let mut next = body;
    next["input"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"message","role":"user","content":"second"}));
    let events = collect(
        try_websocket_stream(
            &base,
            "fixture-key",
            &[],
            "repair-close-thread",
            &next,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, InferenceEvent::Completed(_)))
    );
    server.await.unwrap();
}

#[tokio::test]
async fn repaired_request_disconnect_after_response_created_does_not_replay() {
    use roder_api::provider_error::{ProviderFailure, ProviderFailureKind};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        socket.next().await.unwrap().unwrap();
        socket
            .send(Message::Text(
                json!({"type":"response.completed","response":{"id":"gone-3","output":[]}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let delta: Value =
            serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(delta["previous_response_id"], "gone-3");
        socket
            .send(Message::Text(
                json!({"type":"error","error":{"message":"Invalid previous_response_id."}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let repaired: Value =
            serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert!(repaired.get("previous_response_id").is_none());
        socket
            .send(Message::Text(
                json!({"type":"response.created","response":{"id":"resp-accepted"}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let _ = socket.close(None).await;
    });
    let body =
        json!({"model":"gpt-6-sol","input":[{"type":"message","role":"user","content":"first"}]});
    collect(
        try_websocket_stream(
            &base,
            "fixture-key",
            &[],
            "repair-created-close",
            &body,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap(),
    )
    .await;
    let mut next = body;
    next["input"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"message","role":"user","content":"second"}));
    let stream = try_websocket_stream(
        &base,
        "fixture-key",
        &[],
        "repair-created-close",
        &next,
        ToolNameMapper::new(),
        None,
    )
    .await
    .unwrap()
    .unwrap();
    let results: Vec<_> = stream.collect().await;
    let err = results
        .into_iter()
        .find_map(Result::err)
        .expect("expected StreamInterrupted error when closed after response.created");
    let failure = err.downcast_ref::<ProviderFailure>().unwrap();
    assert_eq!(failure.kind, ProviderFailureKind::StreamInterrupted);
    assert_eq!(failure.response_id.as_deref(), Some("resp-accepted"));
    server.await.unwrap();
}
