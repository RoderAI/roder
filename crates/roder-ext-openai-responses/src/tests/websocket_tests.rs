use std::sync::Arc;
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use roder_api::inference::{InferenceEvent, InferenceEventStream};
use roder_api::provider_error::{ProviderFailure, ProviderFailureKind};
use roder_api::tool_schema::ToolNameMapper;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::Message;

use crate::response_transport::send_responses_request;
use crate::response_websocket::{
    LastResponse, SessionKey, incremental_request, session, try_websocket_stream,
};

pub(super) async fn collect(stream: InferenceEventStream) -> Vec<InferenceEvent> {
    stream.map(|event| event.unwrap()).collect().await
}

#[test]
fn incremental_requests_require_identical_properties_and_exact_history_prefix() {
    let previous = json!({"model":"gpt-6-sol","input":[{"type":"message","role":"user","content":"go"}],"tools":[],"instructions":"stable"});
    let output = json!({"type":"function_call","id":"fc1","call_id":"call1","name":"read_file","arguments":"{}"});
    let last = LastResponse {
        request: previous.clone(),
        output: vec![output.clone()],
        id: "response1".into(),
    };
    let mut next = previous.clone();
    next["input"].as_array_mut().unwrap().extend([
        output,
        json!({"type":"function_call_output","call_id":"call1","output":"ok"}),
    ]);
    let delta = incremental_request(&next, Some(&last));
    assert_eq!(delta["previous_response_id"], "response1");
    assert_eq!(delta["input"].as_array().unwrap().len(), 1);
    for field in [
        "model",
        "instructions",
        "tools",
        "reasoning",
        "context_management",
    ] {
        let mut changed = next.clone();
        changed[field] = json!("changed");
        assert!(
            incremental_request(&changed, Some(&last))
                .get("previous_response_id")
                .is_none(),
            "{field}"
        );
    }
    next["input"][0]["content"] = json!("steered or compacted");
    assert!(
        incremental_request(&next, Some(&last))
            .get("previous_response_id")
            .is_none()
    );
}

#[test]
fn rotated_credentials_or_account_headers_never_reuse_a_session() {
    let key = SessionKey {
        base_url: "http://identity-fixture".into(),
        thread_id: "same-thread".into(),
        token: "first-token".into(),
        headers: vec![("chatgpt-account-id".into(), "account-one".into())],
    };
    let first = session(key.clone()).unwrap();
    assert!(Arc::ptr_eq(&first, &session(key.clone()).unwrap()));
    let mut rotated = key.clone();
    rotated.token = "rotated-token".into();
    assert!(!Arc::ptr_eq(&first, &session(rotated).unwrap()));
    let mut account = key;
    account.headers[0].1 = "account-two".into();
    assert!(!Arc::ptr_eq(&first, &session(account).unwrap()));
}

#[test]
fn native_computer_continuation_uses_previous_response_id_and_only_new_screenshot() {
    let previous = json!({"model":"gpt-6-sol","tools":[{"type":"computer"}],"input":[{"role":"user","content":"go"}]});
    let output = json!({"type":"computer_call","id":"cu_1","call_id":"native_1","actions":[{"type":"screenshot"}],"status":"completed"});
    let last = LastResponse {
        request: previous.clone(),
        output: vec![output.clone()],
        id: "resp_native".into(),
    };
    let mut next = previous;
    let screenshot = json!({"type":"computer_call_output","call_id":"native_1","output":{
        "type":"computer_screenshot","image_url":"data:image/png;base64,YWJj","detail":"original"}});
    next["input"]
        .as_array_mut()
        .unwrap()
        .extend([output, screenshot.clone()]);
    let delta = incremental_request(&next, Some(&last));
    assert_eq!(delta["previous_response_id"], "resp_native");
    assert_eq!(delta["input"], json!([screenshot]));
    assert_eq!(delta["tools"], json!([{"type":"computer"}]));
}

#[tokio::test]
async fn completed_stream_does_not_block_same_thread_compaction() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        for compact in [false, true] {
            let frame = ws.next().await.unwrap().unwrap();
            let request: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
            let output = if compact {
                assert_eq!(request["previous_response_id"], "first");
                assert_eq!(request["input"], json!([{"type":"compaction_trigger"}]));
                json!([{"type":"compaction","id":"boundary","encrypted_content":"opaque"}])
            } else {
                json!([])
            };
            let id = if compact { "second" } else { "first" };
            let reply = json!({"type":"response.completed","response":{"id":id,"output":output}});
            ws.send(Message::Text(reply.to_string().into()))
                .await
                .unwrap();
        }
    });
    let mut body = json!({"model":"fixture","input":[]});
    let mut parent = try_websocket_stream(
        &base,
        "key",
        &[],
        "compact",
        &body,
        ToolNameMapper::new(),
        None,
    )
    .await
    .unwrap()
    .unwrap();
    loop {
        if matches!(
            parent.next().await.unwrap().unwrap(),
            InferenceEvent::Completed(_)
        ) {
            break;
        }
    }
    body["input"] = json!([{"type":"compaction_trigger"}]);
    let events = tokio::time::timeout(Duration::from_secs(2), async {
        collect(
            try_websocket_stream(
                &base,
                "key",
                &[],
                "compact",
                &body,
                ToolNameMapper::new(),
                None,
            )
            .await
            .unwrap()
            .unwrap(),
        )
        .await
    })
    .await
    .expect("completed parent must release the session without another poll");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, InferenceEvent::Completed(_)))
    );
    drop(parent);
    server.await.unwrap();
}

#[tokio::test]
async fn expired_websocket_is_retryable_and_next_attempt_sends_full_history() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for expired in [true, false] {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(tcp).await.unwrap();
            let frame = socket.next().await.unwrap().unwrap();
            let request: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
            assert_eq!(request["input"], json!(["first", "second"]));
            assert!(request.get("previous_response_id").is_none());
            let reply = if expired {
                json!({"type":"error","status":400,"error":{"type":"invalid_request_error","code":"websocket_connection_limit_reached","message":"expired"}})
            } else {
                json!({"type":"response.completed","response":{"id":"fresh","output":[]}})
            };
            socket
                .send(Message::Text(reply.to_string().into()))
                .await
                .unwrap();
        }
    });
    let body = json!({"model":"fixture","input":["first","second"]});
    for expired in [true, false] {
        let stream = try_websocket_stream(
            &base,
            "key",
            &[],
            "expiry",
            &body,
            ToolNameMapper::new(),
            None,
        )
        .await
        .unwrap()
        .unwrap();
        let result = stream.collect::<Vec<_>>().await;
        if expired {
            let failure = result.last().unwrap().as_ref().err().unwrap();
            assert_eq!(
                failure.downcast_ref::<ProviderFailure>().unwrap().kind,
                ProviderFailureKind::StreamInterrupted
            );
        } else {
            assert!(
                result
                    .iter()
                    .any(|event| matches!(event, Ok(InferenceEvent::Completed(_))))
            );
        }
    }
    server.await.unwrap();
}

#[tokio::test]
async fn unsupported_websocket_endpoint_falls_back_to_http_without_sampling_twice() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut first, _) = listener.accept().await.unwrap();
        let mut bytes = [0; 4096];
        let count = first.read(&mut bytes).await.unwrap();
        assert!(
            std::str::from_utf8(&bytes[..count])
                .unwrap()
                .starts_with("GET /responses")
        );
        first
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        drop(first);
        let (mut second, _) = listener.accept().await.unwrap();
        let count = second.read(&mut bytes).await.unwrap();
        assert!(
            std::str::from_utf8(&bytes[..count])
                .unwrap()
                .starts_with("POST /responses")
        );
        second
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
    });
    let body = json!({"model":"gpt-6-sol","input":[]});
    assert!(
        try_websocket_stream(
            &base,
            "fixture-key",
            &[],
            "fallback-thread",
            &body,
            ToolNameMapper::new(),
            None
        )
        .await
        .unwrap()
        .is_none()
    );
    send_responses_request(&base, "fixture-key", &[], None, &body, None)
        .await
        .unwrap();
    server.await.unwrap();
}
