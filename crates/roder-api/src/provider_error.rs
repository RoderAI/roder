//! Typed provider failures shared by transports and the sampling loop.
use std::fmt;
use tokio::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderFailureKind {
    Transport,
    StreamInterrupted,
    RateLimited,
    ServerOverloaded,
    ContextWindowExceeded,
    UsageLimit,
    QuotaExceeded,
    Authentication,
    InvalidRequest,
    Protocol,
    ToolSearchExhausted,
    RequestTooLarge,
}

impl ProviderFailureKind {
    pub fn is_retryable(self) -> bool {
        matches!(
            self,
            Self::Transport | Self::StreamInterrupted | Self::RateLimited | Self::ServerOverloaded
        )
    }

    pub fn retry_cause(self) -> &'static str {
        match self {
            Self::Transport => "transport_error",
            Self::StreamInterrupted => "stream_interrupted",
            Self::RateLimited => "rate_limit",
            Self::ServerOverloaded => "server_overloaded",
            Self::ContextWindowExceeded => "context_window_exceeded",
            Self::UsageLimit => "usage_limit",
            Self::QuotaExceeded => "quota_exceeded",
            Self::Authentication => "authentication",
            Self::InvalidRequest => "invalid_request",
            Self::Protocol => "protocol_error",
            Self::ToolSearchExhausted => "tool_search_exhausted",
            Self::RequestTooLarge => "request_too_large",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProviderFailure {
    pub kind: ProviderFailureKind,
    pub message: String,
    pub provider_code: Option<String>,
    pub status: Option<u16>,
    pub request_id: Option<String>,
    pub response_id: Option<String>,
    /// Absolute monotonic deadline captured on receipt of provider advice.
    pub retry_not_before: Option<Instant>,
    /// Transport already spent this sampling step's request retry budget.
    pub retry_budget_exhausted: bool,
}

impl ProviderFailure {
    pub fn metadata(&self) -> serde_json::Value {
        serde_json::json!({"kind":"provider_failure","cause":self.kind.retry_cause(),
            "providerCode":self.provider_code,"status":self.status,"requestId":self.request_id,
            "responseId":self.response_id,"retryable":self.kind.is_retryable(),
            "retryBudgetExhausted":self.retry_budget_exhausted,
            "retryAfterMs":self.retry_not_before.map(|deadline|deadline.saturating_duration_since(Instant::now()).as_millis().min(u64::MAX as u128) as u64)})
    }

    pub fn new(kind: ProviderFailureKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            provider_code: None,
            status: None,
            request_id: None,
            response_id: None,
            retry_not_before: None,
            retry_budget_exhausted: false,
        }
    }
}

impl fmt::Display for ProviderFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(f)
    }
}
impl std::error::Error for ProviderFailure {}

const DEFAULT_SCRUB_MAX_BYTES: usize = 4096;

/// Human-readable status hint for provider HTTP failures.
pub fn http_status_hint(status: u16) -> &'static str {
    match status {
        400 => "invalid request, model, or provider configuration",
        401 | 403 => "authentication or permission failed",
        402 => "payment required or quota exhausted",
        404 => "endpoint or model not found",
        413 => "request payload too large",
        429 => "rate limited or quota exhausted",
        500..=599 => "provider server error",
        _ => "provider returned a non-success response",
    }
}

/// Redact any non-empty secrets from `text` and truncate safely at a UTF-8
/// character boundary to at most `max_bytes` bytes (excluding any truncation
/// suffix).
pub fn scrub_secrets(text: &str, secrets: &[&str], max_bytes: usize) -> String {
    let trimmed = text.trim();
    let mut redacted = trimmed.to_string();
    for secret in secrets {
        if !secret.is_empty() {
            redacted = redacted.replace(secret, "<redacted>");
        }
    }
    if redacted.len() > max_bytes {
        let mut boundary = max_bytes;
        while boundary > 0 && !redacted.is_char_boundary(boundary) {
            boundary -= 1;
        }
        format!(
            "{}…(truncated, {total} bytes total)",
            &redacted[..boundary],
            total = trimmed.len()
        )
    } else {
        redacted
    }
}

/// Classify a non-success provider HTTP response into a typed [`ProviderFailure`]
/// while scrubbing any supplied auth secrets from the response body.
pub fn classify_http_failure(
    provider_name: &str,
    operation: &str,
    status: u16,
    body: &str,
    secrets: &[&str],
) -> ProviderFailure {
    let hint = http_status_hint(status);
    let scrubbed = scrub_secrets(body, secrets, DEFAULT_SCRUB_MAX_BYTES);
    let body_part = if scrubbed.is_empty() {
        "(empty response body)".to_string()
    } else {
        scrubbed
    };
    let message = format!(
        "{provider_name} {operation} error {status}: {hint}\n\n--- response body ---\n{body_part}"
    );
    let lower = body.to_ascii_lowercase();
    let provider_code = extract_provider_code(body);

    let kind = classify_status_and_body(status, &lower, provider_code.as_deref());
    let mut failure = ProviderFailure::new(kind, message);
    failure.status = Some(status);
    failure.provider_code = provider_code;
    failure
}

fn classify_status_and_body(
    status: u16,
    lower_body: &str,
    provider_code: Option<&str>,
) -> ProviderFailureKind {
    match status {
        401 | 403 => ProviderFailureKind::Authentication,
        413 => ProviderFailureKind::RequestTooLarge,
        402 => ProviderFailureKind::QuotaExceeded,
        429 => {
            if is_quota_exceeded(lower_body, provider_code) {
                ProviderFailureKind::QuotaExceeded
            } else {
                ProviderFailureKind::RateLimited
            }
        }
        500..=599 => ProviderFailureKind::ServerOverloaded,
        400 => {
            if is_context_window_exceeded(lower_body, provider_code) {
                ProviderFailureKind::ContextWindowExceeded
            } else if is_quota_exceeded(lower_body, provider_code) {
                ProviderFailureKind::QuotaExceeded
            } else {
                ProviderFailureKind::InvalidRequest
            }
        }
        404..=499 => {
            if is_quota_exceeded(lower_body, provider_code) {
                ProviderFailureKind::QuotaExceeded
            } else {
                ProviderFailureKind::InvalidRequest
            }
        }
        _ => ProviderFailureKind::Protocol,
    }
}

fn is_context_window_exceeded(lower_body: &str, provider_code: Option<&str>) -> bool {
    if matches!(
        provider_code,
        Some("context_length_exceeded" | "exceed_context_size_error" | "prompt_too_long")
    ) {
        return true;
    }
    [
        "exceed_context_size_error",
        "context_length_exceeded",
        "maximum context length",
        "context length exceeded",
        "context window exceeded",
        "prompt is too long",
        "input is too long",
        "exceeds the context window",
    ]
    .iter()
    .any(|needle| lower_body.contains(needle))
}

fn is_quota_exceeded(lower_body: &str, provider_code: Option<&str>) -> bool {
    if matches!(
        provider_code,
        Some("insufficient_quota" | "quota_exceeded" | "billing_hard_limit_reached")
    ) {
        return true;
    }
    [
        "insufficient_quota",
        "quota_exceeded",
        "exceeded your current quota",
        "billing_hard_limit",
        "credit balance is too low",
        "insufficient credits",
    ]
    .iter()
    .any(|needle| lower_body.contains(needle))
}

fn extract_provider_code(body: &str) -> Option<String> {
    let data: serde_json::Value = serde_json::from_str(body).ok()?;
    data.pointer("/error/code")
        .or_else(|| data.pointer("/error/type"))
        .or_else(|| data.get("code"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_secrets_redacts_and_truncates_at_utf8_boundary() {
        let body = format!("token=sk-secret-123 {} tail", "🚀".repeat(20));
        let scrubbed = scrub_secrets(&body, &["sk-secret-123", ""], 25);
        assert!(!scrubbed.contains("sk-secret-123"));
        assert!(scrubbed.contains("<redacted>"));
        assert!(scrubbed.contains("truncated"));
    }

    #[test]
    fn classify_http_failure_maps_status_and_body_patterns() {
        assert_eq!(
            classify_http_failure("test", "chat", 401, "bad key", &[]).kind,
            ProviderFailureKind::Authentication
        );
        assert_eq!(
            classify_http_failure("test", "chat", 403, "forbidden", &[]).kind,
            ProviderFailureKind::Authentication
        );
        assert_eq!(
            classify_http_failure("test", "chat", 413, "too large", &[]).kind,
            ProviderFailureKind::RequestTooLarge
        );
        assert_eq!(
            classify_http_failure("test", "chat", 429, "slow down", &[]).kind,
            ProviderFailureKind::RateLimited
        );
        assert_eq!(
            classify_http_failure(
                "test",
                "chat",
                429,
                r#"{"error":{"code":"insufficient_quota"}}"#,
                &[]
            )
            .kind,
            ProviderFailureKind::QuotaExceeded
        );
        assert_eq!(
            classify_http_failure("test", "chat", 503, "overloaded", &[]).kind,
            ProviderFailureKind::ServerOverloaded
        );
        assert_eq!(
            classify_http_failure(
                "test",
                "chat",
                400,
                "maximum context length is 128000 tokens",
                &[]
            )
            .kind,
            ProviderFailureKind::ContextWindowExceeded
        );
        let auth_scrub = classify_http_failure(
            "test",
            "chat",
            400,
            "rejected key secret-xyz-999",
            &["secret-xyz-999"],
        );
        assert_eq!(auth_scrub.kind, ProviderFailureKind::InvalidRequest);
        assert_eq!(auth_scrub.status, Some(400));
        assert!(!auth_scrub.message.contains("secret-xyz-999"));
        assert!(auth_scrub.message.contains("<redacted>"));
    }
}
