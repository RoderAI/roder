//! Policy-driven HTTP retry, JSON POST, and SSE POST transport helpers.

use std::pin::Pin;
use std::time::Duration;

use bytes::Bytes;
use futures::Stream;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use roder_api::provider_error::{
    ProviderFailure, ProviderFailureKind, classify_http_failure, scrub_secrets,
};
use roder_api::reliability::{
    ReliabilityRequestPolicy, provider_retry_delay_ms, provider_retry_metadata,
    provider_retry_status_cause,
};
use roder_api::sse::{SseFrame, decode_sse_stream};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::auth::HttpAuth;
use crate::retry::{RetryAfter, extract_request_id};

/// Request metadata, authentication, and retry options passed to transport
/// helpers.
#[derive(Debug, Clone)]
pub struct HttpRequestOptions<'a> {
    pub provider_name: &'a str,
    pub operation: &'a str,
    pub auth: &'a HttpAuth,
    pub headers: &'a [(String, String)],
    pub policy: Option<&'a ReliabilityRequestPolicy>,
    pub timeout: Option<Duration>,
    pub extra_secrets: &'a [&'a str],
}

impl<'a> HttpRequestOptions<'a> {
    pub fn new(provider_name: &'a str, operation: &'a str) -> Self {
        static NO_AUTH: HttpAuth = HttpAuth::None;
        Self {
            provider_name,
            operation,
            auth: &NO_AUTH,
            headers: &[],
            policy: None,
            timeout: None,
            extra_secrets: &[],
        }
    }

    pub fn with_auth(mut self, auth: &'a HttpAuth) -> Self {
        self.auth = auth;
        self
    }

    pub fn with_headers(mut self, headers: &'a [(String, String)]) -> Self {
        self.headers = headers;
        self
    }

    pub fn with_policy(mut self, policy: Option<&'a ReliabilityRequestPolicy>) -> Self {
        self.policy = policy;
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn with_extra_secrets(mut self, extra_secrets: &'a [&'a str]) -> Self {
        self.extra_secrets = extra_secrets;
        self
    }

    fn collect_secrets(&self) -> Vec<&'a str> {
        let mut secrets = Vec::with_capacity(self.extra_secrets.len() + 1);
        if let Some(secret) = self.auth.secret() {
            secrets.push(secret);
        }
        secrets.extend_from_slice(self.extra_secrets);
        secrets
    }
}

/// Successful HTTP response together with any recorded retry telemetry events.
pub struct RetriedResponse {
    pub response: reqwest::Response,
    pub retry_events: Vec<Value>,
    pub request_id: Option<String>,
}

/// Decoded SSE stream returned by [`post_sse`].
pub struct SseStreamResponse {
    pub stream: Pin<Box<dyn Stream<Item = anyhow::Result<SseFrame>> + Send>>,
    pub retry_events: Vec<Value>,
    pub request_id: Option<String>,
}

/// Send an HTTP request using `build_request`, retrying transient transport
/// errors and retryable HTTP status codes according to
/// [`ReliabilityRequestPolicy`] and server `Retry-After` headers.
pub async fn send_with_retry<F>(
    client: &reqwest::Client,
    options: &HttpRequestOptions<'_>,
    build_request: F,
) -> anyhow::Result<RetriedResponse>
where
    F: Fn(&reqwest::Client) -> reqwest::RequestBuilder,
{
    let policy = options.policy.cloned().unwrap_or_default();
    let attempts = policy.provider_retry_max_attempts.max(1);
    let secrets = options.collect_secrets();
    let mut retry_events = Vec::new();
    let mut last_failure: Option<ProviderFailure> = None;

    for attempt in 1..=attempts {
        let mut req = options.auth.apply(build_request(client));
        for (name, value) in options.headers {
            req = req.header(name, value);
        }

        let outcome = match options.timeout {
            Some(timeout) => match tokio::time::timeout(timeout, req.send()).await {
                Ok(res) => Ok(res),
                Err(_) => Err(timeout),
            },
            None => Ok(req.send().await),
        };

        match outcome {
            Ok(Ok(response)) if response.status().is_success() => {
                let request_id = extract_request_id(response.headers());
                return Ok(RetriedResponse {
                    response,
                    retry_events,
                    request_id,
                });
            }
            Ok(Ok(response)) => {
                let status = response.status();
                let retry_after = RetryAfter::from_headers(response.headers());
                let request_id = extract_request_id(response.headers());
                let body = response.text().await.unwrap_or_default();

                let mut failure = classify_http_failure(
                    options.provider_name,
                    options.operation,
                    status.as_u16(),
                    &body,
                    &secrets,
                );
                failure.request_id = request_id;
                failure.retry_not_before = retry_after.and_then(|advice| advice.deadline());

                let retryable = failure.kind.is_retryable()
                    && policy
                        .provider_retry_status_codes
                        .contains(&status.as_u16());
                if retryable && attempt < attempts {
                    retry_events.push(provider_retry_metadata(
                        attempt,
                        &provider_retry_status_cause(status.as_u16()),
                        &policy,
                    ));
                    let local_deadline = tokio::time::Instant::now()
                        + Duration::from_millis(provider_retry_delay_ms(&policy, attempt));
                    let sleep_until = failure
                        .retry_not_before
                        .map_or(local_deadline, |server| server.max(local_deadline));
                    tokio::time::sleep_until(sleep_until).await;
                    last_failure = Some(failure);
                    continue;
                }
                failure.retry_budget_exhausted = retryable && attempt >= attempts;
                return Err(failure.into());
            }
            Ok(Err(err)) => {
                let timed_out = err.is_timeout();
                let message = format!(
                    "{} {} transport error: {}",
                    options.provider_name,
                    options.operation,
                    scrub_secrets(&err.to_string(), &secrets, 1024)
                );
                let failure = ProviderFailure::new(ProviderFailureKind::Transport, message);
                if attempt < attempts {
                    let cause = if timed_out {
                        "transport_timeout"
                    } else {
                        "transport_error"
                    };
                    retry_events.push(provider_retry_metadata(attempt, cause, &policy));
                    sleep_backoff(&policy, attempt).await;
                    last_failure = Some(failure);
                    continue;
                }
                let mut failure = failure;
                failure.retry_budget_exhausted = true;
                return Err(failure.into());
            }
            Err(timeout) => {
                let failure = ProviderFailure::new(
                    ProviderFailureKind::Transport,
                    format!(
                        "{} {} timed out after {}ms",
                        options.provider_name,
                        options.operation,
                        timeout.as_millis()
                    ),
                );
                if attempt < attempts {
                    retry_events.push(provider_retry_metadata(
                        attempt,
                        "response_headers_timeout",
                        &policy,
                    ));
                    sleep_backoff(&policy, attempt).await;
                    last_failure = Some(failure);
                    continue;
                }
                let mut failure = failure;
                failure.retry_budget_exhausted = true;
                return Err(failure.into());
            }
        }
    }

    let mut failure = last_failure.unwrap_or_else(|| {
        ProviderFailure::new(
            ProviderFailureKind::Transport,
            format!("{} {} failed", options.provider_name, options.operation),
        )
    });
    failure.retry_budget_exhausted = true;
    Err(failure.into())
}

/// POST a JSON request body with policy-driven retries and deserialize the JSON
/// response body into `Resp`.
pub async fn post_json<Req, Resp>(
    client: &reqwest::Client,
    url: &str,
    body: &Req,
    options: &HttpRequestOptions<'_>,
) -> anyhow::Result<Resp>
where
    Req: Serialize + ?Sized,
    Resp: DeserializeOwned,
{
    let payload = Bytes::from(serde_json::to_vec(body)?);
    let secrets = options.collect_secrets();
    let retried = send_with_retry(client, options, |http| {
        http.post(url)
            .header(CONTENT_TYPE, "application/json")
            .body(payload.clone())
    })
    .await?;

    let text = retried.response.text().await.map_err(|err| {
        ProviderFailure::new(
            ProviderFailureKind::Transport,
            format!(
                "{} {} response read failed: {}",
                options.provider_name,
                options.operation,
                scrub_secrets(&err.to_string(), &secrets, 1024)
            ),
        )
    })?;

    serde_json::from_str(&text).map_err(|err| {
        ProviderFailure::new(
            ProviderFailureKind::Protocol,
            format!(
                "{} {} returned invalid JSON ({err}): {}",
                options.provider_name,
                options.operation,
                scrub_secrets(&text, &secrets, 1024)
            ),
        )
        .into()
    })
}

/// POST a JSON request body with policy-driven retries and decode the streaming
/// response as [`SseFrame`]s via [`roder_api::sse::decode_sse_stream`].
pub async fn post_sse<Req>(
    client: &reqwest::Client,
    url: &str,
    body: &Req,
    options: &HttpRequestOptions<'_>,
) -> anyhow::Result<SseStreamResponse>
where
    Req: Serialize + ?Sized,
{
    let payload = Bytes::from(serde_json::to_vec(body)?);
    let retried = send_with_retry(client, options, |http| {
        http.post(url)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "text/event-stream")
            .body(payload.clone())
    })
    .await?;

    let stream = decode_sse_stream(retried.response.bytes_stream());
    Ok(SseStreamResponse {
        stream,
        retry_events: retried.retry_events,
        request_id: retried.request_id,
    })
}

async fn sleep_backoff(policy: &ReliabilityRequestPolicy, attempt: u32) {
    let delay_ms = provider_retry_delay_ms(policy, attempt);
    if delay_ms > 0 {
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
    }
}
