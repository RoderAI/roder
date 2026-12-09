//! HTTP transport, retry handling, and failure classification for Responses.

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use roder_api::provider_error::{ProviderFailure, ProviderFailureKind};
use roder_api::reliability::{
    ReliabilityRequestPolicy, provider_retry_delay_ms, provider_retry_metadata,
    provider_retry_status_cause,
};
use serde_json::Value;

use crate::provider_errors::openrouter_context_code;
use crate::request_budget::prepare_request_payload;
use crate::response_extract::stream_error_message;
use crate::stream_diagnostics::provider_request_id;

const DEFAULT_RESPONSES_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const RESPONSES_STREAM_IDLE_TIMEOUT_ENV: &str = "RODER_RESPONSES_STREAM_IDLE_TIMEOUT_MS";
const RESPONSES_HEADER_TIMEOUT_ENV: &str = "RODER_RESPONSES_HEADER_TIMEOUT_MS";
const CODEX_ZSTD_LEVEL: i32 = 3;
const MAX_STICKY_TURN_STATES: usize = 256;

#[derive(Default)]
struct StickyTurnStateCache {
    entries: HashMap<String, String>,
    order: VecDeque<String>,
}

static CODEX_HTTP_TURN_STATES: OnceLock<Mutex<StickyTurnStateCache>> = OnceLock::new();

fn codex_turn_state_cache() -> &'static Mutex<StickyTurnStateCache> {
    CODEX_HTTP_TURN_STATES.get_or_init(|| Mutex::new(StickyTurnStateCache::default()))
}

pub(crate) fn is_codex_backend_url(base_url: &str) -> bool {
    base_url.contains("chatgpt.com/backend-api")
}

fn account_fingerprint(headers: &[(String, String)], api_key: &str) -> String {
    let source = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("chatgpt-account-id"))
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| api_key.trim());
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

pub(crate) fn codex_turn_state_key(
    base_url: &str,
    headers: &[(String, String)],
    api_key: &str,
    session_key: &str,
) -> String {
    let fingerprint = account_fingerprint(headers, api_key);
    format!(
        "{}::{fingerprint}::{session_key}",
        base_url.trim_end_matches('/')
    )
}

pub(crate) fn get_codex_turn_state(key: &str) -> Option<String> {
    let mut cache = codex_turn_state_cache()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    let value = cache.entries.get(key).cloned()?;
    if let Some(pos) = cache.order.iter().position(|existing| existing == key) {
        cache.order.remove(pos);
    }
    cache.order.push_back(key.to_string());
    Some(value)
}

pub(crate) fn record_codex_turn_state(key: &str, state: &str) {
    let trimmed = state.trim();
    if trimmed.is_empty() {
        return;
    }
    let mut cache = codex_turn_state_cache()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if cache.entries.contains_key(key) {
        if let Some(pos) = cache.order.iter().position(|existing| existing == key) {
            cache.order.remove(pos);
        }
    } else if cache.entries.len() >= MAX_STICKY_TURN_STATES
        && let Some(oldest) = cache.order.pop_front()
    {
        cache.entries.remove(&oldest);
    }
    cache.order.push_back(key.to_string());
    cache.entries.insert(key.to_string(), trimmed.to_string());
}

pub(crate) fn clear_codex_turn_state(key: &str) {
    let mut cache = codex_turn_state_cache()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    cache.entries.remove(key);
    if let Some(pos) = cache.order.iter().position(|existing| existing == key) {
        cache.order.remove(pos);
    }
}

pub(crate) fn encode_responses_request_body(
    is_codex: bool,
    raw_bytes: bytes::Bytes,
) -> anyhow::Result<(bytes::Bytes, Option<&'static str>)> {
    if is_codex {
        let compressed = zstd::bulk::compress(&raw_bytes, CODEX_ZSTD_LEVEL)?;
        Ok((bytes::Bytes::from(compressed), Some("zstd")))
    } else {
        Ok((raw_bytes, None))
    }
}

pub(crate) struct RetriedResponse {
    pub(crate) response: reqwest::Response,
    pub(crate) retry_events: Vec<Value>,
    pub(crate) idle_timeout: Duration,
    pub(crate) enforce_stream_idle_timeout: bool,
}

pub(crate) struct ResponseEndpoint {
    pub idle_timeout: Duration,
    pub path: &'static str,
}

pub(crate) fn responses_stream_idle_timeout() -> Duration {
    std::env::var(RESPONSES_STREAM_IDLE_TIMEOUT_ENV)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|millis| *millis > 0)
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_RESPONSES_STREAM_IDLE_TIMEOUT)
}

pub(crate) fn responses_header_timeout(idle_timeout: Duration) -> Duration {
    std::env::var(RESPONSES_HEADER_TIMEOUT_ENV)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|millis| *millis > 0)
        .map(Duration::from_millis)
        .unwrap_or(idle_timeout)
}

pub(crate) async fn send_responses_request(
    base_url: &str,
    api_key: &str,
    headers: &[(String, String)],
    extra_header: Option<(&str, &str)>,
    body: &Value,
    policy: Option<&ReliabilityRequestPolicy>,
) -> anyhow::Result<RetriedResponse> {
    send_responses_request_with_idle_timeout(
        base_url,
        api_key,
        headers,
        extra_header,
        body,
        policy,
        responses_stream_idle_timeout(),
    )
    .await
}

pub(crate) async fn send_responses_request_with_idle_timeout(
    base_url: &str,
    api_key: &str,
    headers: &[(String, String)],
    extra_header: Option<(&str, &str)>,
    body: &Value,
    policy: Option<&ReliabilityRequestPolicy>,
    idle_timeout: Duration,
) -> anyhow::Result<RetriedResponse> {
    send_responses_endpoint(
        base_url,
        api_key,
        headers,
        extra_header,
        body,
        policy,
        ResponseEndpoint {
            idle_timeout,
            path: "responses",
        },
    )
    .await
}

#[cfg_attr(not(test), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn send_responses_request_with_timeouts(
    base_url: &str,
    api_key: &str,
    headers: &[(String, String)],
    extra_header: Option<(&str, &str)>,
    body: &Value,
    policy: Option<&ReliabilityRequestPolicy>,
    header_timeout: Duration,
    idle_timeout: Duration,
    is_codex: bool,
    turn_state_key: Option<&str>,
) -> anyhow::Result<RetriedResponse> {
    send_responses_endpoint_inner(
        base_url,
        api_key,
        headers,
        extra_header,
        body,
        policy,
        header_timeout,
        ResponseEndpoint {
            idle_timeout,
            path: "responses",
        },
        is_codex,
        turn_state_key,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn send_responses_request_with_codex_state(
    base_url: &str,
    api_key: &str,
    headers: &[(String, String)],
    extra_header: Option<(&str, &str)>,
    body: &Value,
    policy: Option<&ReliabilityRequestPolicy>,
    is_codex: bool,
    turn_state_key: Option<&str>,
) -> anyhow::Result<RetriedResponse> {
    let idle_timeout = responses_stream_idle_timeout();
    send_responses_endpoint_inner(
        base_url,
        api_key,
        headers,
        extra_header,
        body,
        policy,
        responses_header_timeout(idle_timeout),
        ResponseEndpoint {
            idle_timeout,
            path: "responses",
        },
        is_codex,
        turn_state_key,
    )
    .await
}

pub(crate) async fn send_responses_endpoint(
    base_url: &str,
    api_key: &str,
    headers: &[(String, String)],
    extra_header: Option<(&str, &str)>,
    body: &Value,
    policy: Option<&ReliabilityRequestPolicy>,
    endpoint: ResponseEndpoint,
) -> anyhow::Result<RetriedResponse> {
    let header_timeout = responses_header_timeout(endpoint.idle_timeout);
    let is_codex = is_codex_backend_url(base_url);
    send_responses_endpoint_inner(
        base_url,
        api_key,
        headers,
        extra_header,
        body,
        policy,
        header_timeout,
        endpoint,
        is_codex,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn send_responses_endpoint_inner(
    base_url: &str,
    api_key: &str,
    headers: &[(String, String)],
    extra_header: Option<(&str, &str)>,
    body: &Value,
    policy: Option<&ReliabilityRequestPolicy>,
    header_timeout: Duration,
    endpoint: ResponseEndpoint,
    is_codex: bool,
    turn_state_key: Option<&str>,
) -> anyhow::Result<RetriedResponse> {
    let ResponseEndpoint {
        idle_timeout,
        path: endpoint,
    } = endpoint;
    let policy = policy.cloned().unwrap_or_default();
    let attempts = policy.provider_retry_max_attempts.max(1);
    let payload = prepare_request_payload(body)?;
    crate::wire_log::log_sent("http", extra_header.map(|(_, value)| value), body);
    let (wire_bytes, content_encoding) = encode_responses_request_body(is_codex, payload.bytes)?;
    let mut sticky_turn_state = turn_state_key.and_then(get_codex_turn_state);
    let has_sticky_header = headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("x-codex-turn-state"))
        || extra_header.is_some_and(|(k, _)| k.eq_ignore_ascii_case("x-codex-turn-state"));
    let client_read_timeout = header_timeout.max(idle_timeout);
    let enforce_stream_idle_timeout = client_read_timeout > idle_timeout;
    let client = responses_stream_client(client_read_timeout)?;
    let mut last_error = None;
    let mut retry_events = Vec::new();
    for attempt in 1..=attempts {
        let mut request = client
            .post(format!("{}/{endpoint}", base_url.trim_end_matches('/')))
            .bearer_auth(api_key);
        for (key, value) in headers {
            request = request.header(key, value);
        }
        if let Some((key, value)) = extra_header
            && !value.is_empty()
        {
            request = request.header(key, value);
        }
        if !has_sticky_header && let Some(ref state) = sticky_turn_state {
            request = request.header("x-codex-turn-state", state);
        }
        if let Some(encoding) = content_encoding {
            request = request.header(reqwest::header::CONTENT_ENCODING, encoding);
        }
        let response = tokio::time::timeout(
            header_timeout,
            request
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(wire_bytes.clone())
                .send(),
        )
        .await;
        match response {
            Ok(Ok(response)) if response.status().is_success() => {
                if let Some(key) = turn_state_key
                    && let Some(state) = response
                        .headers()
                        .get("x-codex-turn-state")
                        .and_then(|value| value.to_str().ok())
                {
                    record_codex_turn_state(key, state);
                }
                retry_events.push(payload.metadata.clone());
                return Ok(RetriedResponse {
                    response,
                    retry_events,
                    idle_timeout,
                    enforce_stream_idle_timeout,
                });
            }
            Ok(Ok(response)) => {
                if let Some(key) = turn_state_key
                    && sticky_turn_state.take().is_some()
                    && !has_sticky_header
                {
                    clear_codex_turn_state(key);
                }
                let status = response.status();
                let retry_after = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(retry_after_deadline);
                let request_id = provider_request_id(response.headers());
                let text = response.text().await.unwrap_or_default();
                let mut failure = http_failure(status, &text, retry_after);
                failure.request_id = request_id;
                let retry_status = if status == reqwest::StatusCode::PAYMENT_REQUIRED
                    && failure.provider_code.as_deref() == Some("in_flight_budget_exhausted")
                {
                    429
                } else {
                    status.as_u16()
                };
                let retryable = failure.kind.is_retryable()
                    && policy.provider_retry_status_codes.contains(&retry_status);
                last_error = Some(failure);
                if retryable && attempt < attempts {
                    push_retry_event(
                        &mut retry_events,
                        attempt,
                        &provider_retry_status_cause(status.as_u16()),
                        &policy,
                    );
                    let local_deadline = tokio::time::Instant::now()
                        + Duration::from_millis(provider_retry_delay_ms(&policy, attempt));
                    tokio::time::sleep_until(
                        retry_after.map_or(local_deadline, |server| server.max(local_deadline)),
                    )
                    .await;
                    continue;
                }
            }
            Ok(Err(err)) => {
                let timed_out = err.is_timeout();
                last_error = Some(ProviderFailure::new(
                    ProviderFailureKind::Transport,
                    if timed_out {
                        format!(
                            "OpenAI Responses request timed out after {}ms: {err}",
                            header_timeout.as_millis()
                        )
                    } else {
                        err.to_string()
                    },
                ));
                if attempt < attempts {
                    let cause = if timed_out {
                        "transport_timeout"
                    } else {
                        "transport_error"
                    };
                    push_retry_event(&mut retry_events, attempt, cause, &policy);
                    retry_sleep(&policy, attempt).await;
                    continue;
                }
            }
            Err(_) => {
                last_error = Some(ProviderFailure::new(
                    ProviderFailureKind::Transport,
                    format!(
                        "OpenAI Responses request timed out waiting for response headers after {}ms",
                        header_timeout.as_millis()
                    ),
                ));
                if attempt < attempts {
                    push_retry_event(
                        &mut retry_events,
                        attempt,
                        "response_headers_timeout",
                        &policy,
                    );
                    retry_sleep(&policy, attempt).await;
                    continue;
                }
            }
        }
        break;
    }
    let mut failure = last_error.unwrap_or_else(|| {
        ProviderFailure::new(
            ProviderFailureKind::Transport,
            "OpenAI Responses request failed",
        )
    });
    failure.retry_budget_exhausted = true;
    Err(failure.into())
}

fn push_retry_event(
    events: &mut Vec<Value>,
    attempt: u32,
    cause: &str,
    policy: &ReliabilityRequestPolicy,
) {
    events.push(provider_retry_metadata(attempt, cause, policy));
}

async fn retry_sleep(policy: &ReliabilityRequestPolicy, attempt: u32) {
    let delay = provider_retry_delay_ms(policy, attempt);
    if delay > 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
}

pub(crate) fn responses_stream_client(idle_timeout: Duration) -> anyhow::Result<reqwest::Client> {
    roder_http_kit::shared_http_client_with_read_timeout(idle_timeout)
}

/// Capture server advice on receipt; body reads and later callers cannot restart it.
pub(crate) fn retry_after_deadline(value: &str) -> Option<tokio::time::Instant> {
    let wall_time = SystemTime::now();
    let received_at = tokio::time::Instant::now();
    let value = value.trim();
    let delay = if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        Duration::from_secs(value.parse().ok()?)
    } else {
        httpdate::parse_http_date(value)
            .ok()?
            .duration_since(wall_time)
            .unwrap_or_default()
    };
    received_at.checked_add(delay)
}

pub(crate) fn http_failure(
    status: reqwest::StatusCode,
    body: &str,
    retry_not_before: Option<tokio::time::Instant>,
) -> ProviderFailure {
    let data: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let credit_reason = if status == reqwest::StatusCode::PAYMENT_REQUIRED {
        match (
            data.pointer("/error/metadata/reason")
                .and_then(Value::as_str),
            data.pointer("/error/metadata/limit_source")
                .and_then(Value::as_str),
        ) {
            (Some("in_flight_budget_exhausted"), Some("openrouter_in_flight_budget")) => {
                Some("in_flight_budget_exhausted")
            }
            (Some("weight_exceeds_budget"), Some("openrouter_credits")) => {
                Some("weight_exceeds_budget")
            }
            _ => None,
        }
    } else {
        None
    };
    let code = credit_reason
        .or_else(|| data.pointer("/error/code").and_then(Value::as_str))
        .or_else(|| openrouter_context_code(status, &data));
    let kind = if status == reqwest::StatusCode::PAYMENT_REQUIRED {
        failure_kind(credit_reason, Some(402))
    } else if status == reqwest::StatusCode::PAYLOAD_TOO_LARGE {
        ProviderFailureKind::RequestTooLarge
    } else if status == reqwest::StatusCode::BAD_REQUEST
        && code.is_none()
        && data
            .pointer("/error/message")
            .and_then(Value::as_str)
            .is_some_and(context_window_message)
    {
        ProviderFailureKind::ContextWindowExceeded
    } else {
        failure_kind(code, Some(status.as_u16()))
    };
    ProviderFailure {
        kind,
        message: format!("OpenAI Responses error {status}: {body}"),
        provider_code: code.map(String::from),
        status: Some(status.as_u16()),
        request_id: None,
        response_id: data
            .get("response_id")
            .and_then(Value::as_str)
            .map(String::from),
        retry_not_before,
        retry_budget_exhausted: false,
    }
}

fn context_window_message(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    [
        "maximum context length",
        "context length exceeded",
        "context window exceeded",
        "input exceeds the context window",
    ]
    .iter()
    .any(|phrase| message.contains(phrase))
}

pub(crate) fn failure_kind(code: Option<&str>, status: Option<u16>) -> ProviderFailureKind {
    match code {
        Some("websocket_connection_limit_reached") => ProviderFailureKind::StreamInterrupted,
        Some("context_length_exceeded" | "context_window_exceeded") => {
            ProviderFailureKind::ContextWindowExceeded
        }
        Some("insufficient_quota" | "quota_exceeded" | "weight_exceeds_budget") => {
            ProviderFailureKind::QuotaExceeded
        }
        Some("usage_limit_reached" | "usage_limit_exceeded") => ProviderFailureKind::UsageLimit,
        Some("rate_limit_exceeded" | "rate_limit" | "slow_down" | "in_flight_budget_exhausted") => {
            ProviderFailureKind::RateLimited
        }
        Some("server_overloaded" | "server_error") => ProviderFailureKind::ServerOverloaded,
        Some(
            "flex_unavailable"
            | "invalid_prompt"
            | "invalid_request_error"
            | "cyber_safety"
            | "bio_safety"
            | "misalignment",
        ) => ProviderFailureKind::InvalidRequest,
        _ => match status {
            Some(402) => ProviderFailureKind::QuotaExceeded,
            Some(401 | 403) => ProviderFailureKind::Authentication,
            Some(429) => ProviderFailureKind::RateLimited,
            Some(500..=599) => ProviderFailureKind::ServerOverloaded,
            _ => ProviderFailureKind::InvalidRequest,
        },
    }
}

pub(crate) fn sse_failure(data: &Value, kind: &str) -> ProviderFailure {
    let error = data
        .get("error")
        .or_else(|| data.pointer("/response/error"))
        .unwrap_or(data);
    let code = error.get("code").and_then(Value::as_str);
    let message = stream_error_message(data, kind);
    let failure_kind = if code.is_none() && context_window_message(&message) {
        ProviderFailureKind::ContextWindowExceeded
    } else {
        failure_kind(code, None)
    };
    let mut failure = ProviderFailure::new(failure_kind, message);
    failure.provider_code = code.map(String::from);
    failure.response_id = data
        .pointer("/response/id")
        .or_else(|| data.get("response_id"))
        .and_then(Value::as_str)
        .map(String::from);
    failure.retry_not_before = error
        .get("retry_after")
        .or_else(|| data.get("retry_after"))
        .and_then(|value| {
            let text = value
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| value.to_string());
            retry_after_deadline(&text)
        });
    failure
}

#[cfg(test)]
#[path = "tests/credit_limit_tests.rs"]
mod credit_limit_tests;
