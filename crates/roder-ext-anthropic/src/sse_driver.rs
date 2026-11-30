use std::collections::VecDeque;
use std::time::Duration;

use bytes::Bytes;
use futures::StreamExt;
use futures::stream::BoxStream;
use roder_api::inference::{InferenceEvent, InferenceEventStream};
use roder_api::reliability::{
    ReliabilityRequestPolicy, provider_retry_delay_ms, provider_retry_metadata,
    provider_retry_status_cause,
};
use roder_api::sse::{SseDecoder, SseFrame};
use serde_json::Value;

/// Caps a single buffered frame so a stream that never sends a frame
/// delimiter cannot grow the buffer without bound.
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

/// Builds a pooled streaming HTTP client whose read timeout comes from
/// `idle_timeout_env` (milliseconds) or falls back to `default_timeout`.
pub fn build_stream_client(
    idle_timeout_env: &str,
    default_timeout: Duration,
) -> anyhow::Result<reqwest::Client> {
    let timeout = std::env::var(idle_timeout_env)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|millis| *millis > 0)
        .map(Duration::from_millis)
        .unwrap_or(default_timeout);
    roder_http_kit::shared_http_client_with_read_timeout(timeout)
}

/// Provider-specific SSE event parser driven by [`SseStreamDriver`] and
/// [`start_sse_stream`].
pub trait SseStreamParser: Send + 'static {
    /// Parses one decoded SSE frame into zero or more canonical inference events.
    fn push_sse_frame(&mut self, frame: &SseFrame) -> anyhow::Result<Vec<InferenceEvent>>;

    /// True once the stream reached a terminal event (`message_stop`, in-stream
    /// `error`, prompt block) and the driver should stop reading immediately.
    fn is_terminal(&self) -> bool;

    /// Whether a `Failed` event observed before any user-visible output may be
    /// retried within the reliability attempt budget.
    fn is_early_failure_retryable(&self) -> bool {
        true
    }

    /// Called when the underlying byte stream reaches EOF before `is_terminal()`
    /// became true. Providers with an explicit stop frame return an error here;
    /// EOF-terminated providers finalize or report truncation.
    fn finish_on_eof(self, received_any_frame: bool) -> anyhow::Result<Vec<InferenceEvent>>;

    /// Context attached when an unterminated trailing frame fails to parse at EOF.
    fn trailing_parse_error_context(&self) -> &'static str;

    /// Error surfaced when an unterminated frame exceeds `MAX_FRAME_BYTES`.
    fn frame_cap_error(&self, max_bytes: usize) -> anyhow::Error;
}

/// HTTP transport and retry settings for one streaming provider turn.
pub struct SseTurnConfig {
    pub provider_name: &'static str,
    pub client: reqwest::Client,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
    pub policy: ReliabilityRequestPolicy,
}

impl SseTurnConfig {
    fn max_attempts(&self) -> u32 {
        self.policy.provider_retry_max_attempts.max(1)
    }

    /**
     * Sends the request, retrying retryable HTTP statuses and transport
     * errors. `attempt` counts attempts across the whole turn so stream-level
     * retries in `stream_sse_turn` share the same budget.
     */
    async fn send(
        &self,
        attempt: &mut u32,
        retry_events: &mut Vec<Value>,
    ) -> anyhow::Result<reqwest::Response> {
        let attempts = self.max_attempts();
        let mut last_error = None;
        while *attempt < attempts {
            *attempt += 1;
            let mut builder = self.client.post(&self.url);
            for (name, value) in &self.headers {
                builder = builder.header(name.as_str(), value.as_str());
            }
            let response = builder.json(&self.body).send().await;
            match response {
                Ok(response) if response.status().is_success() => return Ok(response),
                Ok(response) => {
                    let status = response.status();
                    let text = response.text().await.unwrap_or_default();
                    last_error = Some(anyhow::anyhow!(
                        "{} error {status}: {text}",
                        self.provider_name
                    ));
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
        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("{} request failed", self.provider_name)))
    }
}

/// Sends the first request and returns the retrying SSE event stream for the turn.
pub async fn start_sse_stream<P, F>(
    config: SseTurnConfig,
    make_parser: F,
) -> anyhow::Result<InferenceEventStream>
where
    P: SseStreamParser,
    F: Fn() -> P + Send + Sync + 'static,
{
    let mut attempt = 0;
    let mut retry_events = Vec::new();
    let response = config.send(&mut attempt, &mut retry_events).await?;
    Ok(stream_sse_turn(
        config,
        response,
        attempt,
        retry_events,
        make_parser,
    ))
}

/**
 * Drives the SSE stream with provider-side retries that are only taken while
 * nothing has been emitted yet: a retryable in-stream error payload, an empty
 * body, or a stream that dies before its first event can be replayed without
 * duplicating transcript content. Past the first event, failures surface
 * mid-stream — error payloads as a terminal `InferenceEvent::Failed`,
 * truncation and transport failures as stream errors.
 */
fn stream_sse_turn<P, F>(
    config: SseTurnConfig,
    first_response: reqwest::Response,
    attempts_used: u32,
    retry_events: Vec<Value>,
    make_parser: F,
) -> InferenceEventStream
where
    P: SseStreamParser,
    F: Fn() -> P + Send + Sync + 'static,
{
    Box::pin(async_stream::try_stream! {
        for event in retry_events {
            yield InferenceEvent::ProviderMetadata(event);
        }
        let mut attempt = attempts_used;
        let mut response = Some(first_response);
        'attempts: loop {
            let current = match response.take() {
                Some(current) => current,
                None => {
                    let mut send_retry_events = Vec::new();
                    let result = config.send(&mut attempt, &mut send_retry_events).await;
                    for event in send_retry_events {
                        yield InferenceEvent::ProviderMetadata(event);
                    }
                    result?
                }
            };
            let mut driver = SseStreamDriver::new(current, make_parser());
            // The first event decides whether retrying is still duplicate-safe.
            match driver.next_event().await {
                Some(Ok(InferenceEvent::Failed(failure))) => {
                    if driver.is_early_failure_retryable()
                        && let Some(retry) = early_retry(&config, &mut attempt, "stream_error").await
                    {
                        yield InferenceEvent::ProviderMetadata(retry);
                        continue 'attempts;
                    }
                    yield InferenceEvent::Failed(failure);
                    break 'attempts;
                }
                Some(Ok(event)) => {
                    yield event;
                    while let Some(event) = driver.next_event().await {
                        yield event?;
                    }
                    break 'attempts;
                }
                Some(Err(err)) => {
                    let cause = if driver.received_any_frame() {
                        "stream_closed_before_first_event"
                    } else {
                        "empty_provider_body"
                    };
                    let allowed =
                        driver.received_any_frame() || config.policy.retry_empty_provider_body;
                    let retry = if allowed {
                        early_retry(&config, &mut attempt, cause).await
                    } else {
                        None
                    };
                    if let Some(retry) = retry {
                        yield InferenceEvent::ProviderMetadata(retry);
                        continue 'attempts;
                    }
                    Err(err)?;
                }
                None => break 'attempts,
            }
        }
    })
}

async fn early_retry(config: &SseTurnConfig, attempt: &mut u32, cause: &str) -> Option<Value> {
    if *attempt >= config.max_attempts() {
        return None;
    }
    let metadata = provider_retry_metadata(*attempt, cause, &config.policy);
    retry_sleep(&config.policy, *attempt).await;
    Some(metadata)
}

async fn retry_sleep(policy: &ReliabilityRequestPolicy, attempt: u32) {
    let delay = provider_retry_delay_ms(policy, attempt);
    if delay > 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
}

/**
 * Pulls response chunks and surfaces parsed inference events one at a time so
 * the caller can decide — before anything has been yielded to the host —
 * whether a failed attempt is still duplicate-safe to retry. Stops reading
 * once the parser reports terminal state instead of waiting for server close.
 */
pub struct SseStreamDriver<P> {
    chunks: BoxStream<'static, reqwest::Result<Bytes>>,
    decoder: SseDecoder,
    parser: Option<P>,
    pending: VecDeque<InferenceEvent>,
    pending_error: Option<anyhow::Error>,
    received_frame: bool,
    early_failure_retryable: bool,
    source_done: bool,
    finished: bool,
}

impl<P: SseStreamParser> SseStreamDriver<P> {
    pub fn new(response: reqwest::Response, parser: P) -> Self {
        Self {
            chunks: response.bytes_stream().boxed(),
            decoder: SseDecoder::new(),
            parser: Some(parser),
            pending: VecDeque::new(),
            pending_error: None,
            received_frame: false,
            early_failure_retryable: true,
            source_done: false,
            finished: false,
        }
    }

    pub fn received_any_frame(&self) -> bool {
        self.received_frame
    }

    pub fn is_early_failure_retryable(&self) -> bool {
        self.early_failure_retryable
    }

    pub async fn next_event(&mut self) -> Option<anyhow::Result<InferenceEvent>> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Some(Ok(event));
            }
            if let Some(err) = self.pending_error.take() {
                self.finished = true;
                return Some(Err(err));
            }
            if self.finished {
                return None;
            }
            if self
                .parser
                .as_ref()
                .is_none_or(SseStreamParser::is_terminal)
            {
                self.finished = true;
                return None;
            }
            if self.source_done {
                if let Some(frame) = self.decoder.finish() {
                    self.push_frame(&frame, true);
                    continue;
                }
                self.finished = true;
                let parser = self.parser.take()?;
                match parser.finish_on_eof(self.received_frame) {
                    Ok(events) => {
                        self.pending.extend(events);
                        continue;
                    }
                    Err(err) => return Some(Err(err)),
                }
            }
            match self.chunks.next().await {
                None => self.source_done = true,
                Some(Err(err)) => {
                    self.finished = true;
                    return Some(Err(err.into()));
                }
                Some(Ok(chunk)) => {
                    for frame in self.decoder.push(&chunk) {
                        if !self.push_frame(&frame, false)
                            || self
                                .parser
                                .as_ref()
                                .is_none_or(SseStreamParser::is_terminal)
                        {
                            break;
                        }
                    }
                    if self.pending_error.is_none()
                        && let Some(parser) = self.parser.as_ref()
                        && !parser.is_terminal()
                        && self.decoder.buffered_len() > MAX_FRAME_BYTES
                    {
                        self.pending_error = Some(parser.frame_cap_error(MAX_FRAME_BYTES));
                    }
                }
            }
        }
    }

    fn push_frame(&mut self, frame: &SseFrame, trailing: bool) -> bool {
        self.received_frame = true;
        let Some(parser) = self.parser.as_mut() else {
            return false;
        };
        let trailing_context = parser.trailing_parse_error_context();
        match parser.push_sse_frame(frame) {
            Ok(events) => {
                self.early_failure_retryable = parser.is_early_failure_retryable();
                self.pending.extend(events);
                true
            }
            Err(err) => {
                self.pending_error = Some(if trailing {
                    err.context(trailing_context)
                } else {
                    err
                });
                false
            }
        }
    }
}
