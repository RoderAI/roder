use super::*;

#[path = "openrouter_error.rs"]
mod openrouter_error;

pub(super) struct RetriedResponse {
    pub(super) response: reqwest::Response,
    pub(super) retry_events: Vec<Value>,
    pub(super) idle_timeout: Duration,
}

pub(super) async fn send_responses_request(
    base_url: &str,
    api_key: &str,
    headers: &[(String, String)],
    grok_conversation_id: Option<&str>,
    body: &Value,
    policy: Option<&ReliabilityRequestPolicy>,
) -> anyhow::Result<RetriedResponse> {
    send_responses_request_with_idle_timeout(
        base_url,
        api_key,
        headers,
        grok_conversation_id,
        body,
        policy,
        responses_stream_idle_timeout(),
    )
    .await
}

pub(super) async fn send_responses_request_with_idle_timeout(
    base_url: &str,
    api_key: &str,
    headers: &[(String, String)],
    grok_conversation_id: Option<&str>,
    body: &Value,
    policy: Option<&ReliabilityRequestPolicy>,
    idle_timeout: Duration,
) -> anyhow::Result<RetriedResponse> {
    send_responses_endpoint(
        base_url,
        api_key,
        headers,
        grok_conversation_id,
        body,
        policy,
        ResponseEndpoint {
            idle_timeout,
            path: "responses",
        },
    )
    .await
}

pub(super) struct ResponseEndpoint {
    pub idle_timeout: Duration,
    pub path: &'static str,
}

pub(super) async fn send_responses_endpoint(
    base_url: &str,
    api_key: &str,
    headers: &[(String, String)],
    grok_conversation_id: Option<&str>,
    body: &Value,
    policy: Option<&ReliabilityRequestPolicy>,
    endpoint: ResponseEndpoint,
) -> anyhow::Result<RetriedResponse> {
    let ResponseEndpoint {
        idle_timeout,
        path: endpoint,
    } = endpoint;
    let policy = policy.cloned().unwrap_or_default();
    let attempts = policy.provider_retry_max_attempts.max(1);
    let payload = prepare_request_payload(body)?;
    let client = responses_stream_client(idle_timeout)?;
    let mut last_error = None;
    let mut retry_events = Vec::new();
    for attempt in 1..=attempts {
        let mut request = client
            .post(format!("{}/{endpoint}", base_url.trim_end_matches('/')))
            .bearer_auth(api_key);
        for (key, value) in headers {
            request = request.header(key, value);
        }
        if let Some(thread_id) = grok_conversation_id.filter(|id| !id.is_empty()) {
            request = request.header("x-grok-conv-id", thread_id);
        }
        let response = tokio::time::timeout(
            idle_timeout,
            request
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(payload.bytes.clone())
                .send(),
        )
        .await;
        match response {
            Ok(Ok(response)) if response.status().is_success() => {
                retry_events.push(payload.metadata.clone());
                return Ok(RetriedResponse {
                    response,
                    retry_events,
                    idle_timeout,
                });
            }
            Ok(Ok(response)) => {
                let status = response.status();
                let retry_after = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(retry_after_deadline);
                let request_id = crate::stream_diagnostics::provider_request_id(response.headers());
                let text = response.text().await.unwrap_or_default();
                let mut failure = http_failure(status, &text, retry_after);
                failure.request_id = request_id;
                // OpenRouter's temporary spending hold has HTTP 402 but the
                // same recovery semantics as a rate limit. Let the configured
                // rate-limit retry policy govern only this recognized case.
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
                            idle_timeout.as_millis()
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
                        idle_timeout.as_millis()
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

pub(super) fn responses_stream_client(idle_timeout: Duration) -> anyhow::Result<reqwest::Client> {
    static CLIENTS: std::sync::OnceLock<std::sync::Mutex<HashMap<Duration, reqwest::Client>>> =
        std::sync::OnceLock::new();
    let mut clients = CLIENTS
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| anyhow::anyhow!("Responses client pool lock poisoned"))?;
    if let Some(client) = clients.get(&idle_timeout) {
        return Ok(client.clone());
    }
    let client = reqwest::Client::builder()
        .read_timeout(idle_timeout)
        .build()?;
    // Keep the cache bounded if an embedding changes timeout settings repeatedly.
    if clients.len() >= 8 {
        clients.clear();
    }
    clients.insert(idle_timeout, client.clone());
    Ok(client)
}

/// Capture server advice on receipt; body reads and later callers cannot restart it.
pub(super) fn retry_after_deadline(value: &str) -> Option<tokio::time::Instant> {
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

pub(super) fn http_failure(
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
        .or_else(|| openrouter_error::context_code(status, &data));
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
        // OpenRouter reports an over-long prompt as HTTP 400 with a numeric
        // code and only this message, e.g. "This endpoint's maximum context
        // length is 131072 tokens. However, you requested about 200046 tokens".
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
    ]
    .iter()
    .any(|phrase| message.contains(phrase))
}

pub(super) fn failure_kind(code: Option<&str>, status: Option<u16>) -> ProviderFailureKind {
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

pub(super) fn sse_failure(data: &Value, kind: &str) -> ProviderFailure {
    let error = data
        .get("error")
        .or_else(|| data.pointer("/response/error"))
        .unwrap_or(data);
    let code = error.get("code").and_then(Value::as_str);
    let mut failure =
        ProviderFailure::new(failure_kind(code, None), stream_error_message(data, kind));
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
mod credit_limit_tests {
    use super::*;

    #[test]
    fn provider_overflow_and_size_rejections_trigger_compaction_kinds() {
        // Exact OpenRouter body for a prompt over the endpoint's window.
        let body = r#"{"error":{"message":"This endpoint's maximum context length is 131072 tokens. However, you requested about 200046 tokens (200030 of text input, 16 in the output). Please reduce the length of either one, or use the context-compression plugin to compress your prompt automatically.","code":400,"metadata":{"provider_name":null}}}"#;
        let failure = http_failure(reqwest::StatusCode::BAD_REQUEST, body, None);
        assert_eq!(failure.kind, ProviderFailureKind::ContextWindowExceeded);
        let failure = http_failure(reqwest::StatusCode::PAYLOAD_TOO_LARGE, "", None);
        assert_eq!(failure.kind, ProviderFailureKind::RequestTooLarge);
        let failure = http_failure(
            reqwest::StatusCode::BAD_REQUEST,
            r#"{"error":{"message":"Invalid tool schema","code":400}}"#,
            None,
        );
        assert_eq!(failure.kind, ProviderFailureKind::InvalidRequest);
        let failure = http_failure(
            reqwest::StatusCode::BAD_REQUEST,
            r#"{"error":{"message":"context window setting must be positive","code":400}}"#,
            None,
        );
        assert_eq!(failure.kind, ProviderFailureKind::InvalidRequest);
        let failure = http_failure(
            reqwest::StatusCode::SERVICE_UNAVAILABLE,
            r#"{"error":{"message":"maximum context length provider unavailable","code":503}}"#,
            None,
        );
        assert_ne!(failure.kind, ProviderFailureKind::ContextWindowExceeded);
    }

    #[test]
    fn openrouter_wrapped_context_overflow_preserves_the_upstream_code() {
        let raw = serde_json::json!({"error": {
            "code": "context_length_exceeded", "type": "invalid_request_error",
            "message": "Input including images exceeds the model context window."
        }});
        let body = serde_json::json!({"error": {
            "code": 400, "message": "Provider returned error",
            "metadata": {"raw": raw.to_string(), "provider_name": "synthetic-upstream"}
        }});
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        let failure = http_failure(
            reqwest::StatusCode::BAD_REQUEST,
            &body.to_string(),
            Some(deadline),
        );
        assert_eq!(failure.kind, ProviderFailureKind::ContextWindowExceeded);
        assert_eq!(
            failure.provider_code.as_deref(),
            Some("context_length_exceeded")
        );
        assert_eq!(failure.status, Some(400));
        assert_eq!(failure.retry_not_before, Some(deadline));
    }

    #[test]
    fn explicit_http_error_codes_keep_precedence_over_wrapped_errors() {
        let body = serde_json::json!({"error": {
            "code": "invalid_request_error", "metadata": {
                "raw": r#"{"error":{"code":"context_length_exceeded"}}"#
            }
        }});
        let failure = http_failure(reqwest::StatusCode::BAD_REQUEST, &body.to_string(), None);
        assert_eq!(failure.kind, ProviderFailureKind::InvalidRequest);
        assert_eq!(
            failure.provider_code.as_deref(),
            Some("invalid_request_error")
        );
    }

    #[test]
    fn openrouter_in_flight_limit_preserves_retry_advice_and_is_recoverable() {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
        let body = serde_json::json!({"error":{"code":402,"metadata":{
            "reason":"in_flight_budget_exhausted","limit_source":"openrouter_in_flight_budget"}}});
        let failure = http_failure(
            reqwest::StatusCode::PAYMENT_REQUIRED,
            &body.to_string(),
            Some(deadline),
        );
        assert_eq!(failure.kind, ProviderFailureKind::RateLimited);
        assert!(failure.kind.is_retryable());
        assert_eq!(
            failure.provider_code.as_deref(),
            Some("in_flight_budget_exhausted")
        );
        assert_eq!(failure.status, Some(402));
        assert_eq!(failure.retry_not_before, Some(deadline));
    }

    #[test]
    fn permanent_or_unrecognized_credit_limits_do_not_retry() {
        for metadata in [
            serde_json::json!({"reason":"weight_exceeds_budget","limit_source":"openrouter_credits"}),
            serde_json::json!({"reason":"in_flight_budget_exhausted","limit_source":"other_provider"}),
            serde_json::json!({"reason":"unknown","limit_source":"openrouter_in_flight_budget"}),
            serde_json::Value::Null,
        ] {
            let body = serde_json::json!({"error":{"code":"in_flight_budget_exhausted","metadata":metadata}});
            let failure = http_failure(
                reqwest::StatusCode::PAYMENT_REQUIRED,
                &body.to_string(),
                None,
            );
            assert_eq!(failure.kind, ProviderFailureKind::QuotaExceeded);
            assert!(!failure.kind.is_retryable());
        }
        assert_eq!(
            http_failure(reqwest::StatusCode::PAYMENT_REQUIRED, "not JSON", None).kind,
            ProviderFailureKind::QuotaExceeded
        );
    }
}
