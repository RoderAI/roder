//! Provider-specific HTTP error decoding and user-facing boundary guidance.

use reqwest::StatusCode;
use serde_json::Value;

/// Decode the upstream context code inside OpenRouter's numeric HTTP envelope.
pub(crate) fn openrouter_context_code(
    status: StatusCode,
    response: &Value,
) -> Option<&'static str> {
    if status != StatusCode::BAD_REQUEST {
        return None;
    }
    let raw = response.pointer("/error/metadata/raw")?.as_str()?;
    let upstream: Value = serde_json::from_str(raw).ok()?;
    let error = upstream.get("error")?;
    ["code", "type"]
        .into_iter()
        .find_map(|field| match error.get(field).and_then(Value::as_str) {
            Some("context_length_exceeded") => Some("context_length_exceeded"),
            Some("context_window_exceeded") => Some("context_window_exceeded"),
            _ => None,
        })
}

pub(crate) fn openrouter_error_message(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    let detail = error_body_excerpt(error);
    if lower.contains("401") || lower.contains("unauthorized") {
        return format!(
            "OpenRouter auth failed: {detail}. Check OPENROUTER_API_KEY or configure the provider API key."
        );
    }
    if lower.contains("402")
        || lower.contains("insufficient")
        || lower.contains("credit")
        || lower.contains("balance")
    {
        return format!("OpenRouter credits or quota check failed: {detail}.");
    }
    if lower.contains("429") || lower.contains("rate limit") {
        return format!("OpenRouter rate limit reached: {detail}.");
    }
    if lower.contains("context") && (lower.contains("length") || lower.contains("limit")) {
        return format!("OpenRouter context length exceeded: {detail}.");
    }
    if lower.contains("unsupported")
        || lower.contains("invalid parameter")
        || lower.contains("invalid_request")
        || lower.contains("400")
    {
        return format!("OpenRouter rejected a request parameter: {detail}.");
    }
    if (lower.contains("404") || lower.contains("not found") || lower.contains("unavailable"))
        && lower.contains("model")
    {
        return format!("OpenRouter model unavailable: {detail}.");
    }
    if lower.contains("upstream")
        || lower.contains("temporarily unavailable")
        || lower.contains("502")
        || lower.contains("503")
        || lower.contains("504")
    {
        return format!("OpenRouter upstream provider unavailable: {detail}.");
    }
    format!("OpenRouter Responses error: {detail}")
}

pub(crate) fn fireworks_error_message(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    let detail = error_body_excerpt(error);
    if lower.contains("401") || lower.contains("unauthorized") || lower.contains("403") {
        return format!(
            "Fireworks auth failed: {detail}. Check FIREWORKS_API_KEY or configure the provider API key."
        );
    }
    if lower.contains("402") || lower.contains("payment") || lower.contains("billing") {
        return format!("Fireworks billing or quota check failed: {detail}.");
    }
    if lower.contains("404") && lower.contains("model")
        || lower.contains("not found") && lower.contains("model")
        || lower.contains("not deployed")
    {
        return format!("Fireworks model unavailable: {detail}.");
    }
    if lower.contains("413") || lower.contains("payload too large") {
        return format!("Fireworks payload too large: {detail}.");
    }
    if lower.contains("408") || lower.contains("timeout") {
        return format!("Fireworks request timed out: {detail}.");
    }
    if lower.contains("429") || lower.contains("rate limit") || lower.contains("capacity") {
        return format!("Fireworks rate limit or capacity reached: {detail}.");
    }
    if lower.contains("400") || lower.contains("invalid") || lower.contains("malformed") {
        return format!("Fireworks rejected a request parameter: {detail}.");
    }
    if lower.contains("502")
        || lower.contains("503")
        || lower.contains("504")
        || lower.contains("520")
        || lower.contains("unavailable")
    {
        return format!("Fireworks upstream service unavailable: {detail}.");
    }
    format!("Fireworks Responses error: {detail}")
}

pub(crate) fn error_body_excerpt(body: &str) -> String {
    const MAX_ERROR_BODY_CHARS: usize = 2_000;
    let mut excerpt = body.chars().take(MAX_ERROR_BODY_CHARS).collect::<String>();
    if body.chars().count() > MAX_ERROR_BODY_CHARS {
        excerpt.push_str(" ...");
    }
    excerpt
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn response(raw: Value) -> Value {
        json!({"error": {"code": 400, "message": "Provider returned error",
            "metadata": {"raw": raw}}})
    }

    #[test]
    fn accepts_only_structured_upstream_context_codes() {
        for field in ["code", "type"] {
            for code in ["context_length_exceeded", "context_window_exceeded"] {
                let body = response(json!(json!({"error": {field: code}}).to_string()));
                assert_eq!(
                    openrouter_context_code(StatusCode::BAD_REQUEST, &body),
                    Some(code)
                );
            }
        }
    }

    #[test]
    fn malformed_or_unrelated_upstream_errors_stay_unclassified() {
        for raw in [
            json!("context_length_exceeded"),
            json!(r#"{"error":{"message":"context_length_exceeded"}}"#),
            json!(
                r#"{"error":{"code":"invalid_request_error","message":"maximum context length is a field name"}}"#
            ),
            json!(r#"{"error":{"code":"context_length_exceeded"}"#),
            json!({"error": {"code": "context_length_exceeded"}}),
            Value::Null,
        ] {
            assert_eq!(
                openrouter_context_code(StatusCode::BAD_REQUEST, &response(raw)),
                None
            );
        }
    }

    #[test]
    fn other_http_statuses_keep_their_own_recovery_policy() {
        let body = response(json!(r#"{"error":{"code":"context_length_exceeded"}}"#));
        for status in [
            StatusCode::UNAUTHORIZED,
            StatusCode::PAYMENT_REQUIRED,
            StatusCode::FORBIDDEN,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::INTERNAL_SERVER_ERROR,
            StatusCode::SERVICE_UNAVAILABLE,
        ] {
            assert_eq!(openrouter_context_code(status, &body), None);
        }
    }
}
