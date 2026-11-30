use serde_json::Value;

/// Return the first non-empty, trimmed value from the given environment
/// variable names.
pub fn first_env(vars: &[&str]) -> Option<String> {
    vars.iter()
        .filter_map(|var| std::env::var(var).ok())
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty())
}

/// Extract a non-empty, trimmed string field from a JSON object.
pub fn string_field(config: &Value, key: &str) -> Option<String> {
    config
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Strip trailing slashes from an HTTP base URL.
pub fn normalize_base_url(url: &str) -> String {
    url.trim_end_matches('/').to_string()
}

/// Convert an `http://` or `https://` URL to its WebSocket equivalent.
pub fn http_to_ws_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        url.to_string()
    }
}

/// Encode key/value pairs into a URL query string.
pub fn encode_query_pairs<K: AsRef<str>, V: AsRef<str>>(pairs: &[(K, V)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", key.as_ref(), urlencoding::encode(value.as_ref())))
        .collect::<Vec<_>>()
        .join("&")
}

/// Quote a string for safe inclusion in a POSIX shell command.
pub fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'/' | b':' | b'=')
        })
    {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_and_converts_schemes() {
        assert_eq!(
            normalize_base_url("https://api.example.com///"),
            "https://api.example.com"
        );
        assert_eq!(
            http_to_ws_url("https://api.example.com/v1"),
            "wss://api.example.com/v1"
        );
        assert_eq!(
            http_to_ws_url("http://127.0.0.1:8080"),
            "ws://127.0.0.1:8080"
        );
        assert_eq!(http_to_ws_url("wss://already.ws"), "wss://already.ws");
    }

    #[test]
    fn encodes_query_pairs_and_shell_quotes() {
        assert_eq!(
            encode_query_pairs(&[("path", "src/a b.rs"), ("env", "A=1")]),
            "path=src%2Fa%20b.rs&env=A%3D1"
        );
        assert_eq!(shell_quote("echo"), "echo");
        assert_eq!(shell_quote("hello world"), "'hello world'");
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn extracts_nonempty_string_fields() {
        let value = serde_json::json!({ "ok": "  hi  ", "blank": "   ", "num": 42 });
        assert_eq!(string_field(&value, "ok").as_deref(), Some("hi"));
        assert_eq!(string_field(&value, "blank"), None);
        assert_eq!(string_field(&value, "num"), None);
    }
}
