use std::fmt;

use serde_json::Value;

/// Wrapper that keeps secrets out of `Debug`/log output.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Redacted(pub String);

impl Redacted {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Recursively redact secret-like keys in a JSON value.
pub fn redact_json(value: &Value) -> Value {
    match value {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, value)| {
                    if is_secret_like_key(key) {
                        (key.clone(), Value::String("<redacted>".to_string()))
                    } else {
                        (key.clone(), redact_json(value))
                    }
                })
                .collect(),
        ),
        Value::Array(values) => Value::Array(values.iter().map(redact_json).collect()),
        _ => value.clone(),
    }
}

/// Recursively redact an optional JSON value, returning `Value::Null` for `None`.
pub fn redact_value(value: Option<&Value>) -> Value {
    value.map(redact_json).unwrap_or(Value::Null)
}

/// Redact a secret token and common credential markers from free-form text.
pub fn redact_text(text: &str, token: &str) -> String {
    let mut out = if token.is_empty() {
        text.to_string()
    } else {
        text.replace(token, "<redacted>")
    };
    for marker in ["authorization", "api_key", "secret", "token", "bearer"] {
        out = out.replace(marker, "<redacted>");
        out = out.replace(&marker.to_ascii_uppercase(), "<redacted>");
    }
    out
}

fn is_secret_like_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.contains("secret")
        || key.contains("token")
        || key.contains("api_key")
        || key.contains("credential")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_top_level_and_nested_secret_fields() {
        let redacted = redact_json(&serde_json::json!({
            "token": "plain-token",
            "api_key": "plain-key",
            "region": "iad",
            "connector": {"api_key": "nested-key"},
            "policy": {"allow": ["github.com"]}
        }));

        assert_eq!(redacted["token"], "<redacted>");
        assert_eq!(redacted["api_key"], "<redacted>");
        assert_eq!(redacted["region"], "iad");
        assert_eq!(redacted["connector"]["api_key"], "<redacted>");
        assert_eq!(redacted["policy"]["allow"][0], "github.com");
        let serialized = redacted.to_string();
        assert!(!serialized.contains("plain-token"));
        assert!(!serialized.contains("plain-key"));
        assert!(!serialized.contains("nested-key"));
    }

    #[test]
    fn redacted_wrapper_hides_value_in_debug() {
        let secret = Redacted("top-secret".to_string());
        assert_eq!(secret.as_str(), "top-secret");
        assert!(!secret.is_empty());
        assert_eq!(format!("{secret:?}"), "<redacted>");
    }

    #[test]
    fn redact_text_scrubs_token_and_markers() {
        let scrubbed = redact_text("Bearer secret-123 authorization failed", "secret-123");
        assert!(!scrubbed.contains("secret-123"));
        assert!(!scrubbed.contains("authorization"));
        assert_eq!(redact_text("plain error", ""), "plain error");
    }
}
