//! HTTP SSE streaming loop with client-executed tool-search continuation.

use std::time::Duration;

use roder_api::inference::{InferenceEvent, InferenceEventStream};
use roder_api::provider_error::{ProviderFailure, ProviderFailureKind};
use roder_api::sse::{SseDecoder, SseFrame};
use roder_api::tool_schema::ToolNameMapper;
use serde_json::{Value, json};

use crate::client_search::{ClientToolSearchContext, execute_client_searches};
use crate::response_events::{
    ResponsesStreamState, SseEvent, events_from_sse_event, sse_event_from_frame,
};
use crate::response_transport::{send_responses_request, sse_failure};
use crate::stream_diagnostics::ResponseStreamDiagnostics;

/// Bounded number of in-turn client-executed tool-search continuations.
pub(crate) const MAX_CLIENT_TOOL_SEARCH_ROUNDS: usize = 3;
const MAX_SSE_FRAME_BYTES: usize = 16 * 1024 * 1024;

pub(crate) fn stream_responses_sse_with_client_tool_search(
    response: reqwest::Response,
    tool_name_map: ToolNameMapper,
    retry_events: Vec<Value>,
    idle_timeout: Duration,
    continuation: Option<ClientToolSearchContext>,
) -> InferenceEventStream {
    let enforce_stream_idle_timeout =
        crate::response_transport::responses_header_timeout(idle_timeout) > idle_timeout;
    stream_responses_sse_with_options(
        response,
        tool_name_map,
        retry_events,
        idle_timeout,
        enforce_stream_idle_timeout,
        continuation,
    )
}

pub(crate) fn stream_responses_sse_with_options(
    response: reqwest::Response,
    tool_name_map: ToolNameMapper,
    retry_events: Vec<Value>,
    mut idle_timeout: Duration,
    enforce_stream_idle_timeout: bool,
    mut continuation: Option<ClientToolSearchContext>,
) -> InferenceEventStream {
    Box::pin(async_stream::try_stream! {
        use futures::StreamExt as _;

        for retry_event in retry_events {
            yield InferenceEvent::ProviderMetadata(retry_event);
        }

        let mut response = response;
        let mut search_history = Vec::new();
        let mut state = ResponsesStreamState {
            tool_name_map,
            ..Default::default()
        };
        for round in 0..=MAX_CLIENT_TOOL_SEARCH_ROUNDS {
            let diagnostics = ResponseStreamDiagnostics::from_response(&response, idle_timeout);
            let mut chunks = response.bytes_stream();
            let mut decoder = SseDecoder::new();
            state.terminal = false;
            state.response_id = None;
            state.successful = false;
            state.streamed_final_text = false;
            state.current_message_phase.clear();
            state.response_output.clear();

            while let Some(chunk) = if enforce_stream_idle_timeout {
                match tokio::time::timeout(idle_timeout, chunks.next()).await {
                    Ok(next) => next,
                    Err(_) => {
                        let mut failure = diagnostics.attach(ProviderFailure::new(
                            ProviderFailureKind::StreamInterrupted,
                            diagnostics.timeout_error().to_string(),
                        ));
                        failure.response_id = state.response_id.clone();
                        Err(failure)?;
                        unreachable!()
                    }
                }
            } else {
                chunks.next().await
            } {
                let chunk = chunk.map_err(|error| {
                    let mut failure = diagnostics.attach(ProviderFailure::new(
                        ProviderFailureKind::StreamInterrupted,
                        diagnostics.read_error(error).to_string(),
                    ));
                    failure.response_id = state.response_id.clone();
                    failure
                })?;
                for frame in decoder.push(&chunk) {
                    let Some(event) = decode_frame(frame)? else {
                        continue;
                    };
                    for mut inference_event in events_from_sse_event(&event, &mut state) {
                        if matches!(inference_event, InferenceEvent::Completed(_))
                            && continuation.is_some()
                            && !state.pending_client_tool_searches.is_empty()
                        {
                            continue;
                        }
                        if let InferenceEvent::ProviderMetadata(metadata) = &mut inference_event
                            && metadata.get("output").is_some()
                        {
                            if !state.pending_client_tool_searches.is_empty() {
                                continue;
                            }
                            let mut output = search_history.clone();
                            output.extend(state.response_output.clone());
                            metadata["output"] = json!(output);
                        }
                        if matches!(inference_event, InferenceEvent::Failed(_)) {
                            if let Some(message) = state.protocol_failure.take() {
                                Err(ProviderFailure::new(ProviderFailureKind::Protocol, message))?;
                            }
                            let mut failure = diagnostics.attach(sse_failure(
                                &event.data,
                                event.event.as_deref().unwrap_or("response.failed"),
                            ));
                            if failure.response_id.is_none() {
                                failure.response_id = state.response_id.clone();
                            }
                            Err(failure)?;
                        }
                        yield inference_event;
                    }
                    if state.terminal {
                        break;
                    }
                }
                if state.terminal {
                    break;
                }
                validate_sse_frame_size(decoder.buffered_len())?;
            }

            let trailing_event = if state.terminal {
                None
            } else if let Some(frame) = decoder.finish() {
                decode_frame(frame)?
            } else {
                None
            };
            if let Some(event) = trailing_event {
                for mut inference_event in events_from_sse_event(&event, &mut state) {
                    if matches!(inference_event, InferenceEvent::Completed(_))
                        && continuation.is_some()
                        && !state.pending_client_tool_searches.is_empty()
                    {
                        continue;
                    }
                    if let InferenceEvent::ProviderMetadata(metadata) = &mut inference_event
                        && metadata.get("output").is_some()
                    {
                        if !state.pending_client_tool_searches.is_empty() {
                            continue;
                        }
                        let mut output = search_history.clone();
                        output.extend(state.response_output.clone());
                        metadata["output"] = json!(output);
                    }
                    if matches!(inference_event, InferenceEvent::Failed(_)) {
                        if let Some(message) = state.protocol_failure.take() {
                            Err(ProviderFailure::new(ProviderFailureKind::Protocol, message))?;
                        }
                        let mut failure = diagnostics.attach(sse_failure(
                            &event.data,
                            event.event.as_deref().unwrap_or("response.failed"),
                        ));
                        if failure.response_id.is_none() {
                            failure.response_id = state.response_id.clone();
                        }
                        Err(failure)?;
                    }
                    yield inference_event;
                }
            }

            if !state.terminal {
                let mut failure = diagnostics.attach(ProviderFailure::new(
                    ProviderFailureKind::StreamInterrupted,
                    "stream closed before response.completed",
                ));
                failure.response_id = state.response_id.clone();
                Err(failure)?;
            }

            if !state.successful {
                break;
            }
            let pending = std::mem::take(&mut state.pending_client_tool_searches);
            let Some(ctx) = continuation.as_mut() else {
                break;
            };
            if pending.is_empty() {
                break;
            }

            if round == MAX_CLIENT_TOOL_SEARCH_ROUNDS {
                Err(ProviderFailure::new(
                    ProviderFailureKind::ToolSearchExhausted,
                    "Responses client tool-search continuation limit exhausted",
                ))?;
            }
            let execution = execute_client_searches(ctx, &mut state, pending)?;
            search_history.extend(execution.history);
            for event in execution.events {
                yield event;
            }

            let retried = send_responses_request(
                &ctx.base_url,
                &ctx.api_key,
                &ctx.headers,
                ctx.extra_header.as_ref().map(|(k, v)| (k.as_str(), v.as_str())),
                &ctx.body,
                ctx.policy.as_ref(),
            )
            .await?;
            for retry_event in retried.retry_events {
                yield InferenceEvent::ProviderMetadata(retry_event);
            }
            idle_timeout = retried.idle_timeout;
            response = retried.response;
        }
    })
}

fn validate_sse_frame_size(bytes: usize) -> anyhow::Result<()> {
    if bytes > MAX_SSE_FRAME_BYTES {
        return Err(ProviderFailure::new(
            ProviderFailureKind::Protocol,
            "Responses SSE frame exceeds 16 MiB",
        )
        .into());
    }
    Ok(())
}

fn decode_frame(frame: SseFrame) -> anyhow::Result<Option<SseEvent>> {
    validate_sse_frame_size(frame.data.len())?;
    let event = sse_event_from_frame(frame).map_err(|error| {
        anyhow::Error::from(ProviderFailure::new(
            ProviderFailureKind::Protocol,
            format!("invalid Responses SSE data: {error}"),
        ))
    })?;
    if let Some(event) = &event {
        crate::wire_log::log_received("http", None, &event.data);
    }
    Ok(event)
}
