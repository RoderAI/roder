use std::time::Duration;

use roder_api::provider_error::ProviderFailureKind;

use crate::response_transport::{http_failure, sse_failure};

#[test]
fn native_overflow_is_classified_even_when_the_provider_omits_an_error_code() {
    let message = "Your input exceeds the context window of this model. Please adjust your input and try again.";
    let body = serde_json::json!({"error": {"message": message}});
    assert_eq!(
        http_failure(reqwest::StatusCode::BAD_REQUEST, &body.to_string(), None).kind,
        ProviderFailureKind::ContextWindowExceeded
    );
    let event = serde_json::json!({"response": {"error": {"message": message}}});
    assert_eq!(
        sse_failure(&event, "response.failed").kind,
        ProviderFailureKind::ContextWindowExceeded
    );
}

#[test]
fn provider_overflow_and_size_rejections_trigger_compaction_kinds() {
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
        let body =
            serde_json::json!({"error":{"code":"in_flight_budget_exhausted","metadata":metadata}});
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
