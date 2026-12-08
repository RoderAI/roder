use std::time::Duration;

use bytes::Bytes;
use futures::StreamExt;
use http::{HeaderMap, HeaderValue};
use roder_api::inference::{CompletionMetadata, InferenceEvent, InferenceEventStream};
use roder_api::reliability::{
    ReliabilityRequestPolicy, provider_retry_delay_ms, provider_retry_metadata,
    provider_retry_status_cause,
};
use roder_api::tool_schema::ToolNameMapper;
use serde_json::Value;

use crate::auth::{ResolvedBedrockAuth, apply_resolved_auth};
use crate::event_stream::{ConverseStreamState, EventStreamDecoder};

const DEFAULT_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const STREAM_IDLE_TIMEOUT_ENV: &str = "RODER_BEDROCK_STREAM_IDLE_TIMEOUT_MS";

pub(crate) fn bedrock_stream_client(force_http1: bool) -> anyhow::Result<reqwest::Client> {
    let timeout = std::env::var(STREAM_IDLE_TIMEOUT_ENV)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|millis| *millis > 0)
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_STREAM_IDLE_TIMEOUT);
    if !force_http1 {
        return roder_http_kit::shared_http_client_with_read_timeout(timeout);
    }
    Ok(reqwest::Client::builder()
        .http1_only()
        .pool_max_idle_per_host(16)
        .tcp_keepalive(Duration::from_secs(30))
        .read_timeout(timeout)
        .build()?)
}

pub(crate) struct BedrockTurnRequest {
    pub(crate) client: reqwest::Client,
    pub(crate) url: String,
    pub(crate) auth: ResolvedBedrockAuth,
    pub(crate) body: Value,
    pub(crate) mapper: ToolNameMapper,
    pub(crate) policy: ReliabilityRequestPolicy,
}

impl BedrockTurnRequest {
    fn max_attempts(&self) -> u32 {
        self.policy.provider_retry_max_attempts.max(1)
    }

    async fn send_once(
        &self,
        body_bytes: &Bytes,
        attempt: &mut u32,
        retry_events: &mut Vec<Value>,
    ) -> anyhow::Result<reqwest::Response> {
        let attempts = self.max_attempts();
        let mut last_error = None;
        while *attempt < attempts {
            *attempt += 1;
            let mut headers = HeaderMap::new();
            headers.insert(
                http::header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            apply_resolved_auth(&self.url, &self.auth, body_bytes, &mut headers)?;
            let mut builder = self.client.post(&self.url);
            for (name, value) in &headers {
                if let Ok(v) = value.to_str() {
                    builder = builder.header(name.as_str(), v);
                }
            }
            match builder.body(body_bytes.clone()).send().await {
                Ok(response) if response.status().is_success() => return Ok(response),
                Ok(response) => {
                    let status = response.status();
                    let text = response.text().await.unwrap_or_default();
                    last_error = Some(anyhow::anyhow!("Amazon Bedrock error {status}: {text}"));
                    let retryable = self
                        .policy
                        .provider_retry_status_codes
                        .contains(&status.as_u16());
                    if !retryable {
                        break;
                    }
                    if *attempt < attempts {
                        retry_events.push(provider_retry_metadata(
                            *attempt,
                            &provider_retry_status_cause(status.as_u16()),
                            &self.policy,
                        ));
                        retry_sleep(&self.policy, *attempt).await;
                    }
                }
                Err(err) => {
                    last_error = Some(err.into());
                    if *attempt < attempts {
                        retry_events.push(provider_retry_metadata(
                            *attempt,
                            "transport_error",
                            &self.policy,
                        ));
                        retry_sleep(&self.policy, *attempt).await;
                    }
                }
            }
        }
        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("Amazon Bedrock request failed")))
    }
}

pub(crate) async fn start_bedrock_stream(
    turn: BedrockTurnRequest,
) -> anyhow::Result<InferenceEventStream> {
    let body_bytes = Bytes::from(serde_json::to_vec(&turn.body)?);
    let mut attempt = 0;
    let mut retry_events = Vec::new();
    let first_response = turn
        .send_once(&body_bytes, &mut attempt, &mut retry_events)
        .await?;

    Ok(Box::pin(async_stream::try_stream! {
        for event in retry_events {
            yield InferenceEvent::ProviderMetadata(event);
        }
        let max_attempts = turn.max_attempts();
        let mut response = Some(first_response);
        'attempts: loop {
            let current = match response.take() {
                Some(current) => current,
                None => {
                    let mut send_retries = Vec::new();
                    let res = turn.send_once(&body_bytes, &mut attempt, &mut send_retries).await;
                    for event in send_retries {
                        yield InferenceEvent::ProviderMetadata(event);
                    }
                    res?
                }
            };

            let mut decoder = EventStreamDecoder::new();
            let mut state = ConverseStreamState::new(turn.mapper.clone());
            let mut bytes_stream = current.bytes_stream();
            while let Some(chunk_res) = bytes_stream.next().await {
                let chunk = match chunk_res {
                    Ok(chunk) => chunk,
                    Err(_err) if !state.emitted_output() && attempt < max_attempts => {
                        let meta = provider_retry_metadata(attempt, "stream_transport_error", &turn.policy);
                        attempt += 1;
                        retry_sleep(&turn.policy, attempt).await;
                        yield InferenceEvent::ProviderMetadata(meta);
                        continue 'attempts;
                    }
                    Err(err) => {
                        Err(anyhow::anyhow!("Amazon Bedrock stream error: {err}"))?;
                        unreachable!();
                    }
                };
                let frames = decoder.push(&chunk)?;
                for frame in frames {
                    match state.apply_frame(&frame) {
                        Ok(events) => {
                            for ev in events {
                                yield ev;
                            }
                            if state.is_terminated() {
                                break 'attempts;
                            }
                        }
                        Err(_err) if !state.emitted_output() && attempt < max_attempts => {
                            let meta = provider_retry_metadata(attempt, "stream_exception", &turn.policy);
                            attempt += 1;
                            retry_sleep(&turn.policy, attempt).await;
                            yield InferenceEvent::ProviderMetadata(meta);
                            continue 'attempts;
                        }
                        Err(err) => {
                            Err(err)?;
                            unreachable!();
                        }
                    }
                }
            }
            if decoder.has_trailing_bytes() {
                Err(anyhow::anyhow!("Amazon Bedrock stream ended with truncated EventStream frame"))?;
            }
            for ev in state.flush_remaining() {
                yield ev;
            }
            yield InferenceEvent::Completed(CompletionMetadata {
                stop_reason: state.stop_reason().map(str::to_string),
                provider_response_id: None,
            });
            break 'attempts;
        }
    }))
}

async fn retry_sleep(policy: &ReliabilityRequestPolicy, attempt: u32) {
    let delay = provider_retry_delay_ms(policy, attempt);
    if delay > 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
}
