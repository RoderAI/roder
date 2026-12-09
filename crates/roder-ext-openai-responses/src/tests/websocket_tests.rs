use crate::tests::ws_target;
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

/// With the instructions in `input`, later Codex rounds stay incremental and
/// never repeat the instruction message; changed instructions restart the chain.
#[test]
fn codex_instruction_message_is_sent_once_per_response_chain() {
    use roder_api::transcript::{TranscriptItem, UserMessage};
    let mut request = super::request();
    request.model.provider = roder_api::catalog::PROVIDER_CODEX.to_string();
    let first = crate::engine::OpenAiResponsesEngine::map_request(&request);
    assert_eq!(first["input"][0]["role"], "developer");
    request.transcript.extend([
        TranscriptItem::AssistantMessage(roder_api::transcript::AssistantMessage {
            text: "Sure".into(),
            phase: None,
        }),
        TranscriptItem::UserMessage(UserMessage::text("next")),
    ]);
    let second = crate::engine::OpenAiResponsesEngine::map_request(&request);
    let sent = first["input"].as_array().unwrap().len();
    let last = LastResponse {
        request: first.clone(),
        output: vec![second["input"][sent].clone()],
        id: "response1".into(),
    };
    let delta = incremental_request(&second, Some(&last));
    assert_eq!(delta["previous_response_id"], "response1");
    assert!(delta.get("instructions").is_none());
    let input = delta["input"].as_array().unwrap();
    assert_eq!(input.len(), 1);
    assert_eq!(input[0]["role"], "user");

    request.instructions.system = Some("changed".into());
    let changed = crate::engine::OpenAiResponsesEngine::map_request(&request);
    let full = incremental_request(&changed, Some(&last));
    assert!(full.get("previous_response_id").is_none());
    assert_eq!(full["input"][0]["content"][0]["text"], "changed");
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
        ws_target(&base, "key", "compact"),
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
                ws_target(&base, "key", "compact"),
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
            ws_target(&base, "key", "expiry"),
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
            ws_target(&base, "fixture-key", "fallback-thread"),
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

/// Replays three turns laid out the way the runtime builds them: a stable
/// head, then per turn `[context block][prompt]` and the persisted reply
/// (`ProviderMetadata` with the raw output, then the assistant message).
/// Because each turn's context block is persisted and replayed in place, the
/// first request of every later turn extends the previous turn's request plus
/// its output, so it can go out as an incremental `previous_response_id` call.
#[test]
fn turn_first_requests_are_incremental_when_context_blocks_replay_in_place() {
    use roder_api::context::ContextBlockKind;
    use roder_api::transcript::{AssistantMessage, TranscriptItem, UserMessage};

    let block = |turn: usize| {
        TranscriptItem::UserMessage(UserMessage::context_block(
            format!("Likely entry points for task {turn}"),
            "entrypoints",
            ContextBlockKind::EntrypointHint,
        ))
    };
    let body_for = |transcript: &[TranscriptItem]| {
        let mut request = crate::tests::request();
        request.transcript = transcript.to_vec();
        crate::OpenAiResponsesEngine::map_request(&request)
    };
    let mut transcript = vec![TranscriptItem::UserMessage(UserMessage::text(
        "<skills>stable index</skills>",
    ))];
    let mut last: Option<LastResponse> = None;
    for turn in 1..=3 {
        transcript.push(block(turn));
        transcript.push(TranscriptItem::UserMessage(UserMessage::text(format!(
            "task {turn}"
        ))));
        let body = body_for(&transcript);
        if let Some(last) = &last {
            let delta = incremental_request(&body, Some(last));
            assert_eq!(
                delta["previous_response_id"],
                format!("resp_{}", turn - 1),
                "turn {turn}"
            );
            let input = body["input"].as_array().unwrap();
            assert_eq!(
                delta["input"],
                json!(input[input.len() - 2..]),
                "turn {turn}"
            );

            // Without the previous turn's block in history (the layout before
            // blocks were persisted) the same request has to resend everything.
            let without_previous_block: Vec<_> = transcript
                .iter()
                .filter(|item| *item != &block(turn - 1))
                .cloned()
                .collect();
            let full = incremental_request(&body_for(&without_previous_block), Some(last));
            assert!(full.get("previous_response_id").is_none(), "turn {turn}");
        }
        let output = json!({
            "id": format!("msg_{turn}"), "type": "message", "role": "assistant",
            "status": "completed",
            "content": [{"type": "output_text", "text": format!("done {turn}"), "annotations": []}]
        });
        last = Some(LastResponse {
            request: body,
            output: vec![output.clone()],
            id: format!("resp_{turn}"),
        });
        transcript.push(TranscriptItem::ProviderMetadata(
            json!({"id": format!("resp_{turn}"), "output": [output]}),
        ));
        transcript.push(TranscriptItem::AssistantMessage(AssistantMessage {
            text: format!("done {turn}"),
            phase: Some("final_answer".to_string()),
        }));
    }
}
