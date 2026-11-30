use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use serde_json::{Map, Value, json};

use crate::types::{Freshness, WebSearchUsage};

pub fn non_empty(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

pub fn string_field(value: &Value, names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|name| value.get(*name).and_then(Value::as_str).and_then(non_empty))
}

pub fn number_field(value: &Value, names: &[&str]) -> Option<f64> {
    names
        .iter()
        .find_map(|name| value.get(*name).and_then(Value::as_f64))
}

pub fn number_to_u32(value: Option<&Value>) -> Option<u32> {
    value
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
}

pub fn string_array_field(value: &Value, name: &str) -> Vec<String> {
    value
        .get(name)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .filter_map(non_empty)
                .collect()
        })
        .unwrap_or_default()
}

pub fn joined_string_array_items(value: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        let items = value.get(*name)?.as_array()?;
        let joined = items
            .iter()
            .filter_map(Value::as_str)
            .filter_map(non_empty)
            .collect::<Vec<_>>()
            .join("\n\n");
        (!joined.is_empty()).then_some(joined)
    })
}

pub fn default_request_id(raw: &Value) -> Option<String> {
    string_field(
        raw,
        &[
            "request_id",
            "requestId",
            "search_id",
            "searchId",
            "id",
            "run_id",
        ],
    )
}

pub fn warnings_from_raw(raw: &Value) -> Vec<String> {
    raw.get("warnings")
        .and_then(Value::as_array)
        .map(|warnings| {
            warnings
                .iter()
                .filter_map(|warning| match warning {
                    Value::String(message) => non_empty(message),
                    Value::Object(_) => string_field(warning, &["message"]),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn usage_from_raw(raw: &Value) -> Option<WebSearchUsage> {
    let usage = raw
        .get("usage")
        .or_else(|| raw.get("usage_info"))
        .or_else(|| raw.get("usageInfo"))
        .or_else(|| raw.get("creditsUsed"))?;

    if let Some(items) = usage.as_array() {
        let requests = items
            .iter()
            .filter_map(|item| number_to_u32(item.get("count")))
            .fold(0u32, u32::saturating_add);
        return Some(WebSearchUsage {
            requests: (requests > 0).then_some(requests),
            input_tokens: None,
            output_tokens: None,
            cost_usd: None,
            provider_metadata: usage.clone(),
        });
    }

    Some(WebSearchUsage {
        requests: number_to_u32(
            usage
                .get("searches")
                .or_else(|| usage.get("requests"))
                .or_else(|| usage.get("num_searches")),
        )
        .or_else(|| number_to_u32(Some(usage))),
        input_tokens: number_to_u32(
            usage
                .get("input_tokens")
                .or_else(|| usage.get("prompt_tokens"))
                .or_else(|| usage.get("inputTokens")),
        ),
        output_tokens: number_to_u32(
            usage
                .get("output_tokens")
                .or_else(|| usage.get("completion_tokens"))
                .or_else(|| usage.get("outputTokens")),
        ),
        cost_usd: usage
            .get("cost_usd")
            .or_else(|| usage.get("costUsd"))
            .and_then(Value::as_f64),
        provider_metadata: usage.clone(),
    })
}

pub fn extract_error_message(raw: &Value, fallback: &str) -> Option<String> {
    let error = raw.get("error")?;
    let message = match error {
        Value::String(message) => non_empty(message),
        Value::Object(_) => string_field(error, &["message", "error"]),
        _ => None,
    }
    .or_else(|| string_field(raw, &["message"]))
    .unwrap_or_else(|| {
        let rendered = error.to_string();
        if rendered.is_empty() || rendered == "null" {
            fallback.to_string()
        } else {
            rendered
        }
    });
    Some(message)
}

pub fn metadata_without_fields(value: &Value, excluded: &[&str]) -> Value {
    let Some(object) = value.as_object() else {
        return json!({});
    };
    let mut metadata = Map::new();
    for (key, value) in object {
        if !excluded.contains(&key.as_str()) {
            metadata.insert(key.clone(), value.clone());
        }
    }
    Value::Object(metadata)
}

pub fn freshness_name(freshness: Option<Freshness>) -> Option<&'static str> {
    match freshness {
        Some(Freshness::Day) => Some("day"),
        Some(Freshness::Week) => Some("week"),
        Some(Freshness::Month) => Some("month"),
        Some(Freshness::Year) => Some("year"),
        None => None,
    }
}

pub fn redact_secrets(input: &str, secrets: &[&str]) -> String {
    let mut redacted = input.to_string();
    for secret in secrets {
        let secret = secret.trim();
        if !secret.is_empty() {
            redacted = redacted.replace(secret, "[redacted]");
        }
    }
    redacted
}

pub fn bearer_headers(api_key: &str, extra: &[(&'static str, &str)]) -> anyhow::Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    let value = format!("Bearer {api_key}");
    headers.insert(AUTHORIZATION, HeaderValue::from_str(&value)?);
    for (name, val) in extra {
        headers.insert(HeaderName::from_static(name), HeaderValue::from_str(val)?);
    }
    Ok(headers)
}
