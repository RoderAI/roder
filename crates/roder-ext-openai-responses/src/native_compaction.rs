//! Native Responses remote compaction (`compaction_trigger`) flow.

use futures::StreamExt;
use roder_api::inference::{
    AgentInferenceRequest, InferenceEvent, InferenceEventStream, InferenceTurnContext,
};
use roder_api::provider_error::{ProviderFailure, ProviderFailureKind};
use serde_json::{Value, json};

use crate::engine::OpenAiResponsesEngine;
use crate::instructions::instruction_input_items;
use crate::request_mapping::{RequestMappingOptions, map_request_with_options};
use crate::response_stream::stream_responses_sse_with_client_tool_search;
use crate::response_transport::send_responses_request;
use crate::response_websocket::{WebsocketTarget, try_websocket_stream, websocket_requested};

pub(crate) async fn compact(
    engine: &OpenAiResponsesEngine,
    ctx: InferenceTurnContext<'_>,
    mut request: AgentInferenceRequest,
) -> anyhow::Result<Option<InferenceEventStream>> {
    // The endpoint decides model support, including newly released models and
    // custom aliases absent from Roder's catalog. Never substitute a summary.
    if !engine.supports_native_compaction() {
        return Ok(None);
    }
    let key = engine.api_key.as_deref().ok_or_else(|| {
        ProviderFailure::new(
            ProviderFailureKind::Authentication,
            "Responses compaction requires authentication",
        )
    })?;
    // Compaction is its own sampling step, not the parent turn's structured
    // answer or forced tool selection. Match Codex's schema-free prompt.
    request.output = Default::default();
    engine.apply_provider_capabilities(&mut request);
    request.tool_choice = roder_api::tools::ToolChoice::Auto;
    let (mut body, names) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: engine.dialect.as_ref(),
            thread_id: Some(ctx.thread_id),
        },
    );
    body.as_object_mut().unwrap().remove("context_management");
    // Every request re-sends the instruction messages, so the compacted
    // window must not keep a second copy of them.
    let instruction_items = instruction_input_items(&request, engine.dialect.as_ref()).len();
    let retained = retained_client_messages(&body, instruction_items);
    body["input"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"compaction_trigger"}));
    let stream = if websocket_requested(&engine.base_url) {
        try_websocket_stream(
            WebsocketTarget {
                base_url: &engine.base_url,
                token: key,
                headers: &engine.headers,
                thread_id: ctx.thread_id,
                turn_id: ctx.turn_id,
            },
            &body,
            names.clone(),
            None,
        )
        .await?
    } else {
        None
    };
    let stream = match stream {
        Some(stream) => stream,
        None => {
            let response = send_responses_request(
                &engine.base_url,
                key,
                &engine.headers,
                None,
                &body,
                request.runtime.reliability.as_ref(),
            )
            .await?;
            stream_responses_sse_with_client_tool_search(
                response.response,
                names,
                response.retry_events,
                response.idle_timeout,
                None,
            )
        }
    };
    Ok(Some(compaction_stream(stream, retained)))
}

/// The newest client messages kept beside the compaction boundary, skipping
/// the `instruction_items` leading messages that came from the instructions.
fn retained_client_messages(body: &Value, instruction_items: usize) -> Vec<Value> {
    let mut chars = 0;
    let mut retained: Vec<_> = body["input"]
        .as_array()
        .and_then(|items| items.get(instruction_items..))
        .into_iter()
        .flatten()
        .rev()
        .filter(|item| {
            item["type"] == "message"
                && matches!(item["role"].as_str(), Some("user" | "developer" | "system"))
        })
        .filter(|item| {
            let count = item.to_string().len();
            if chars > 0 && chars + count > 40_000 {
                false
            } else {
                chars += count;
                true
            }
        })
        .cloned()
        .collect();
    retained.reverse();
    retained
}

pub(crate) fn compaction_stream(
    mut stream: InferenceEventStream,
    retained: Vec<Value>,
) -> InferenceEventStream {
    Box::pin(async_stream::try_stream! {
        let mut boundary = None;
        while let Some(event) = stream.next().await {
            match event? {
                InferenceEvent::Compaction(progress) => {
                    if progress.status == "completed" && let Some(item) = progress.item.clone() {
                        if item.get("encrypted_content").and_then(Value::as_str).is_none_or(|value| value.is_empty()) {
                            Err(ProviderFailure::new(ProviderFailureKind::Protocol, "compaction boundary is missing encrypted content"))?;
                        }
                        if boundary.as_ref().is_some_and(|prior: &Value| {
                            prior.get("id") != item.get("id")
                                || prior.get("encrypted_content") != item.get("encrypted_content")
                        }) {
                            Err(ProviderFailure::new(ProviderFailureKind::Protocol, "compaction response contains multiple opaque boundaries"))?;
                        }
                        if boundary.is_none() {
                            boundary = Some(item);
                        }
                    }
                    yield InferenceEvent::Compaction(progress);
                }
                InferenceEvent::Completed(completion) => {
                    let item = boundary.ok_or_else(|| {
                        ProviderFailure::new(
                            ProviderFailureKind::Protocol,
                            "compaction completed without an opaque boundary",
                        )
                    })?;
                    let mut window = retained.clone();
                    window.push(item.clone());
                    yield InferenceEvent::ProviderMetadata(json!({"output": [item], "compacted_input": window}));
                    yield InferenceEvent::Completed(completion);
                    return;
                }
                InferenceEvent::ToolCallCompleted(_) => {
                    Err(ProviderFailure::new(ProviderFailureKind::Protocol, "compaction emitted an executable tool call"))?;
                }
                InferenceEvent::Usage(usage) => yield InferenceEvent::Usage(usage),
                InferenceEvent::ProviderMetadata(metadata) if metadata.get("output").is_none() => {
                    yield InferenceEvent::ProviderMetadata(metadata)
                }
                InferenceEvent::Failed(failure) => {
                    Err(ProviderFailure::new(ProviderFailureKind::Protocol, failure.message))?
                }
                _ => {}
            }
        }
        Err(ProviderFailure::new(
            ProviderFailureKind::StreamInterrupted,
            "compaction stream ended before terminal completion",
        ))?;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::catalog::{PROVIDER_CODEX, PROVIDER_OPENAI};
    use roder_api::inference::{
        CompactionProgress, CompletionMetadata, HostedWebSearchMode, InferenceEngine,
    };
    use roder_api::provider_capabilities::{RemoteCompaction, ResponsesProviderCapabilities};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn custom_responses_provider_keeps_local_compaction_fallback() {
        let engine = OpenAiResponsesEngine::new_custom_provider(
            None,
            "custom",
            "Custom",
            "https://custom.example/v1",
            Default::default(),
        );
        assert!(!engine.requires_native_compaction());
        let stream = engine
            .compact_turn(
                InferenceTurnContext {
                    thread_id: "thread",
                    turn_id: "turn",
                    tool_executor: None,
                },
                crate::tests::request(),
            )
            .await
            .unwrap();
        assert!(stream.is_none());
    }

    #[test]
    fn compacted_window_replays_all_retained_items_without_pruning_before_boundary() {
        use roder_api::transcript::{TranscriptItem, UserMessage};
        let mut request = crate::tests::request();
        let window = json!([
            {"type":"message","role":"user","content":[{"type":"input_text","text":"retain goal"}]},
            {"type":"compaction","id":"boundary","encrypted_content":"opaque"},
            {"type":"message","role":"assistant","content":[{"type":"output_text","text":"retained state"}]}
        ]);
        request.transcript = vec![
            TranscriptItem::UserMessage(UserMessage::text("old history")),
            TranscriptItem::ProviderMetadata(json!({"output":window,"compacted_input":window})),
            TranscriptItem::UserMessage(UserMessage::text("new instruction")),
        ];
        let body = OpenAiResponsesEngine::map_request(&request);
        assert_eq!(body["input"][0], window[0]);
        assert_eq!(body["input"][1], window[1]);
        assert_eq!(body["input"][2], window[2]);
        assert_eq!(body["input"].as_array().unwrap().len(), 4);
    }

    #[tokio::test]
    async fn in_progress_compaction_is_not_committed_and_duplicate_done_is_deduplicated() {
        let boundary = json!({"type":"compaction","id":"boundary","encrypted_content":"opaque"});
        let progress = |status: &str, item: Value| {
            InferenceEvent::Compaction(CompactionProgress {
                status: status.into(),
                item_id: Some("boundary".into()),
                tokens_before: None,
                tokens_after: None,
                duration_ms: None,
                item: Some(item),
            })
        };
        let events = vec![
            progress(
                "in_progress",
                json!({"type":"compaction","id":"boundary","status":"in_progress"}),
            ),
            progress("completed", boundary.clone()),
            progress("completed", boundary),
            InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("completed".into()),
                provider_response_id: None,
            }),
        ];
        let stream: InferenceEventStream =
            Box::pin(futures::stream::iter(events.into_iter().map(Ok)));
        let events: Vec<_> = compaction_stream(stream, vec![])
            .map(|event| event.unwrap())
            .collect()
            .await;
        assert!(matches!(events[0], InferenceEvent::Compaction(_)));
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, InferenceEvent::ProviderMetadata(_)))
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, InferenceEvent::Completed(_)))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn codex_compaction_boundary_is_not_committed_before_disconnect() {
        let boundary = json!({"type":"compaction","id":"boundary","encrypted_content":"opaque"});
        let progress = CompactionProgress {
            status: "completed".into(),
            item_id: Some("boundary".into()),
            tokens_before: None,
            tokens_after: None,
            duration_ms: None,
            item: Some(boundary),
        };
        let stream: InferenceEventStream = Box::pin(futures::stream::iter(vec![
            Ok(InferenceEvent::Compaction(progress)),
            Err(ProviderFailure::new(ProviderFailureKind::StreamInterrupted, "closed").into()),
        ]));
        let retained = vec![json!({"type":"message","role":"user","content":"goal"})];
        let mut stream = compaction_stream(stream, retained);
        assert!(matches!(
            stream.next().await.unwrap().unwrap(),
            InferenceEvent::Compaction(_)
        ));
        assert_eq!(
            stream
                .next()
                .await
                .unwrap()
                .unwrap_err()
                .downcast_ref::<ProviderFailure>()
                .unwrap()
                .kind,
            ProviderFailureKind::StreamInterrupted
        );
    }

    #[tokio::test]
    async fn api_key_and_codex_compaction_use_streamed_trigger_and_replay_opaque_state() {
        for provider in [PROVIDER_OPENAI, PROVIDER_CODEX] {
            for model in ["gpt-5.5", "uncatalogued-openai-model"] {
                check_streamed_compaction(provider, model).await;
            }
        }
        check_streamed_compaction("custom", "custom-model").await;
    }

    async fn check_streamed_compaction(provider: &str, model: &str) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let boundary = json!({"id":"compaction1","type":"compaction","encrypted_content":"opaque"});
        let server_boundary = boundary.clone();
        let expected_model = model.to_string();
        // Every request leads with the per-turn context message; Codex also
        // carries the instructions as a developer message before it.
        let codex = provider == PROVIDER_CODEX;
        let lead = 1 + usize::from(codex);
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let mut buf = [0; 4096];
            let header_end = loop {
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0);
                bytes.extend_from_slice(&buf[..n]);
                if let Some(end) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
                    break end + 4;
                }
            };
            let header = String::from_utf8_lossy(&bytes[..header_end]);
            assert!(header.starts_with("POST /responses HTTP/1.1"), "{header}");
            assert!(
                header
                    .to_lowercase()
                    .contains("authorization: bearer fixture-key")
            );
            let length: usize = header
                .lines()
                .find_map(|line| {
                    line.to_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|s| s.trim().parse().ok())
                })
                .unwrap();
            while bytes.len() < header_end + length {
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0);
                bytes.extend_from_slice(&buf[..n]);
            }
            let body: Value = serde_json::from_slice(&bytes[header_end..]).unwrap();
            assert_eq!(body["model"], expected_model);
            if codex {
                assert!(body.get("instructions").is_none());
                assert_eq!(body["input"][0]["role"], "developer");
                assert_eq!(body["input"][0]["content"][0]["text"], "be helpful");
            } else {
                assert_eq!(body["instructions"], "be helpful");
            }
            assert_eq!(
                body["input"][lead - 1]["content"][0]["text"],
                "Developer context (this turn):\nturn context"
            );
            assert_eq!(body["stream"], true);
            assert_eq!(body["store"], false);
            assert!(
                body["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|tool| tool["name"] == "echo")
            );
            if expected_model == "custom-model" {
                assert_eq!(body["tools"][0]["type"], "web_search");
                assert_eq!(body["tools"][0]["external_web_access"], false);
            }
            assert_eq!(body["tool_choice"], "auto");
            assert!(body.get("context_management").is_none());
            assert!(body.get("max_output_tokens").is_none());
            assert!(body["text"].get("format").is_none());
            let input = body["input"].as_array().unwrap();
            assert_eq!(input.len(), 3 + lead);
            assert_eq!(input[lead]["content"][0]["text"], "Hello");
            assert_eq!(input[lead + 1]["content"][0]["text"], "Hi");
            assert_eq!(input.last().unwrap(), &json!({"type":"compaction_trigger"}));
            let done = json!({"type":"response.output_item.done","item":server_boundary});
            let completed = json!({"type":"response.completed","response":{"id":"compact-response","output":[server_boundary],"usage":{"input_tokens":100,"output_tokens":20,"total_tokens":120}}});
            let sse = format!("data: {done}\n\ndata: {completed}\n\n");
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}", sse.len()).as_bytes()).await.unwrap();
        });
        let engine = if provider == "custom" {
            OpenAiResponsesEngine::new_custom_provider(
                Some("fixture-key".into()),
                provider,
                "Custom",
                base,
                ResponsesProviderCapabilities {
                    remote_compaction: Some(RemoteCompaction::V2),
                    external_web_access: Some(false),
                },
            )
        } else {
            OpenAiResponsesEngine::new_with_config(
                Some("fixture-key".into()),
                provider,
                base,
                vec![],
            )
        };
        assert!(engine.supports_native_compaction());
        assert_eq!(engine.requires_native_compaction(), provider != "custom");
        let mut request = crate::tests::request();
        request.model.provider = provider.into();
        request.model.model = model.into();
        request.instructions.developer_context = Some("turn context".into());
        if provider == "custom" {
            request.runtime.hosted_web_search.mode = HostedWebSearchMode::Live;
        }
        request.tool_choice = roder_api::tools::ToolChoice::Specific("echo".into());
        let mut stream = engine
            .compact_turn(
                InferenceTurnContext {
                    thread_id: "real-thread",
                    turn_id: "real-turn",
                    tool_executor: None,
                },
                request.clone(),
            )
            .await
            .unwrap()
            .unwrap();
        let mut completed = 0;
        let mut usage = 0;
        let mut metadata = None;
        while let Some(event) = stream.next().await {
            match event.unwrap() {
                InferenceEvent::ProviderMetadata(value)
                    if value.get("compacted_input").is_some() =>
                {
                    let window = value["compacted_input"].as_array().unwrap();
                    assert_eq!(window.len(), 2);
                    assert_eq!(window[0]["content"][0]["text"], "Hello");
                    assert_eq!(window[1], boundary);
                    metadata = Some(value);
                }
                InferenceEvent::Completed(_) => completed += 1,
                InferenceEvent::Usage(tokens) => usage += tokens.total_tokens,
                _ => {}
            }
        }
        assert_eq!(completed, 1);
        assert_eq!(usage, 120);
        request
            .transcript
            .push(roder_api::transcript::TranscriptItem::ProviderMetadata(
                metadata.unwrap(),
            ));
        request
            .transcript
            .push(roder_api::transcript::TranscriptItem::UserMessage(
                roder_api::transcript::UserMessage::text("continue"),
            ));
        let next = OpenAiResponsesEngine::map_request(&request);
        // The window holds neither the instruction nor the context message, so
        // replay sends each once.
        assert_eq!(next["input"].as_array().unwrap().len(), 3 + lead);
        assert_eq!(next["input"][lead]["content"][0]["text"], "Hello");
        assert_eq!(next["input"][lead + 1], boundary);
        assert_eq!(next["input"][lead + 2]["content"][0]["text"], "continue");
        server.await.unwrap();
    }
}
