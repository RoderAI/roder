use roder_web_search::{
    WebSearchProviderConfig, WebSearchUsage, non_empty, number_to_u32, string_array_field,
    string_field, usage_from_raw, warnings_from_raw,
};
use serde_json::{Map, Value, json};

use crate::client::{dedupe_nonempty, parallel_error_message};

const MAX_EXTRACT_URLS: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParallelExtractRequest {
    pub urls: Vec<String>,
    pub objective: Option<String>,
    pub search_queries: Vec<String>,
    pub max_chars_total: Option<u32>,
    pub session_id: Option<String>,
    pub full_content: bool,
    pub max_chars_per_result: Option<u32>,
}

impl ParallelExtractRequest {
    pub fn from_tool_arguments(arguments: &Value) -> anyhow::Result<Self> {
        let mut urls = string_array_field(arguments, "urls");
        if urls.is_empty()
            && let Some(url) = string_field(arguments, &["url"])
        {
            urls.push(url);
        }
        urls = dedupe_nonempty(urls);
        if urls.is_empty() {
            anyhow::bail!("parallel_extract requires at least one url");
        }
        if urls.len() > MAX_EXTRACT_URLS {
            anyhow::bail!("parallel_extract supports at most {MAX_EXTRACT_URLS} urls");
        }
        for url in &urls {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                anyhow::bail!("parallel_extract urls must start with http:// or https://");
            }
        }
        let full_content = arguments
            .get("full_content")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || arguments
                .get("include_content")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        Ok(Self {
            urls,
            objective: string_field(arguments, &["objective", "query"]),
            search_queries: string_array_field(arguments, "search_queries"),
            max_chars_total: number_to_u32(arguments.get("max_chars_total")),
            session_id: string_field(arguments, &["session_id"]),
            full_content,
            max_chars_per_result: number_to_u32(arguments.get("max_chars_per_result")),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParallelExtractResult {
    pub url: String,
    pub title: Option<String>,
    pub publish_date: Option<String>,
    pub excerpts: Vec<String>,
    pub full_content: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParallelExtractError {
    pub url: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParallelExtractResponse {
    pub provider: String,
    pub extract_id: Option<String>,
    pub session_id: Option<String>,
    pub results: Vec<ParallelExtractResult>,
    pub errors: Vec<ParallelExtractError>,
    pub warnings: Vec<String>,
    pub usage: Option<WebSearchUsage>,
    pub raw: Value,
}

impl ParallelExtractResponse {
    pub fn data(&self, config: &WebSearchProviderConfig) -> Value {
        let mut value = json!({
            "provider": self.provider,
            "provider_request_id": config.provider_request_id.clone().or_else(|| self.extract_id.clone()),
            "extract_id": self.extract_id,
            "session_id": self.session_id,
            "results": self.results.iter().map(|result| json!({
                "url": result.url,
                "title": result.title,
                "publish_date": result.publish_date,
                "excerpts": result.excerpts,
                "full_content": result.full_content,
            })).collect::<Vec<_>>(),
            "errors": self.errors.iter().map(|error| json!({
                "url": error.url,
                "message": error.message,
            })).collect::<Vec<_>>(),
            "warnings": self.warnings,
            "usage": self.usage,
        });
        if config.debug_raw_response {
            value["raw"] = self.raw.clone();
        }
        value
    }
}

pub fn parallel_extract_request_body(request: &ParallelExtractRequest) -> Value {
    let mut body = json!({ "urls": request.urls });
    if let Some(objective) = request.objective.as_deref() {
        body["objective"] = json!(objective);
    }
    if !request.search_queries.is_empty() {
        body["search_queries"] = json!(request.search_queries);
    }
    if let Some(max_chars_total) = request.max_chars_total {
        body["max_chars_total"] = json!(max_chars_total);
    }
    if let Some(session_id) = request.session_id.as_deref() {
        body["session_id"] = json!(session_id);
    }
    let mut advanced = Map::new();
    if request.full_content {
        let value = match request.max_chars_per_result {
            Some(max) => json!({ "max_chars_per_result": max }),
            None => json!(true),
        };
        advanced.insert("full_content".to_string(), value);
    } else if let Some(max) = request.max_chars_per_result {
        advanced.insert(
            "excerpt_settings".to_string(),
            json!({ "max_chars_per_result": max }),
        );
    }
    if !advanced.is_empty() {
        body["advanced_settings"] = Value::Object(advanced);
    }
    body
}

pub fn parallel_extract_request_id(raw: &Value) -> Option<String> {
    string_field(
        raw,
        &["extract_id", "extractId", "request_id", "requestId", "id"],
    )
}

pub fn normalize_parallel_extract_response(raw: Value) -> anyhow::Result<ParallelExtractResponse> {
    if let Some(message) = parallel_error_message(&raw) {
        anyhow::bail!("{message}");
    }
    let results = raw
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(extract_result_from_value)
        .collect::<Vec<_>>();
    let errors = extract_errors_from_raw(&raw);
    if results.is_empty() && errors.is_empty() {
        anyhow::bail!("Parallel extract response did not contain any usable results");
    }
    Ok(ParallelExtractResponse {
        provider: "parallel".to_string(),
        extract_id: parallel_extract_request_id(&raw),
        session_id: string_field(&raw, &["session_id", "sessionId"]),
        results,
        errors,
        warnings: warnings_from_raw(&raw),
        usage: usage_from_raw(&raw),
        raw,
    })
}

pub fn render_parallel_extract_response(response: &ParallelExtractResponse) -> String {
    let mut lines = Vec::new();
    if let Some(extract_id) = response.extract_id.as_deref() {
        lines.push(format!("Extract ID: {extract_id}"));
    }
    if let Some(session_id) = response.session_id.as_deref() {
        lines.push(format!("Session ID: {session_id}"));
    }
    if !response.results.is_empty() {
        lines.push(format!("Results ({})", response.results.len()));
        for (index, result) in response.results.iter().enumerate() {
            let title = result
                .title
                .as_deref()
                .filter(|v| !v.is_empty())
                .unwrap_or("(untitled)");
            lines.push(format!("{}. {title}", index + 1));
            lines.push(format!("   URL: {}", result.url));
            if let Some(publish_date) = result.publish_date.as_deref() {
                lines.push(format!("   Published: {publish_date}"));
            }
            if !result.excerpts.is_empty() {
                lines.push("   Excerpts:".to_string());
                for excerpt in &result.excerpts {
                    for line in excerpt.lines() {
                        lines.push(format!("     {line}"));
                    }
                    lines.push(String::new());
                }
            }
            if let Some(full_content) = result.full_content.as_deref() {
                lines.push("   Full content:".to_string());
                for line in full_content.lines() {
                    lines.push(format!("     {line}"));
                }
                lines.push(String::new());
            }
        }
    }
    if !response.errors.is_empty() {
        lines.push(format!("Errors ({})", response.errors.len()));
        for error in &response.errors {
            match error.url.as_deref() {
                Some(url) => lines.push(format!("- {url}: {}", error.message)),
                None => lines.push(format!("- {}", error.message)),
            }
        }
    }
    if !response.warnings.is_empty() {
        lines.push(format!("Warnings: {}", response.warnings.join("; ")));
    }
    lines.join("\n").trim().to_string()
}

fn extract_result_from_value(value: &Value) -> Option<ParallelExtractResult> {
    let url = string_field(value, &["url", "link", "source_url", "sourceUrl"])?;
    let excerpts = string_array_field(value, "excerpts");
    let full_content = string_field(
        value,
        &[
            "full_content",
            "fullContent",
            "content",
            "markdown",
            "raw_content",
            "rawContent",
        ],
    );
    if excerpts.is_empty() && full_content.is_none() {
        return None;
    }
    Some(ParallelExtractResult {
        url,
        title: string_field(value, &["title", "name", "headline"]),
        publish_date: string_field(
            value,
            &[
                "publish_date",
                "publishDate",
                "published_at",
                "publishedAt",
                "date",
            ],
        ),
        excerpts,
        full_content,
    })
}

fn extract_errors_from_raw(raw: &Value) -> Vec<ParallelExtractError> {
    raw.get("errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .filter_map(|error| match error {
                    Value::String(msg) => {
                        non_empty(msg).map(|message| ParallelExtractError { url: None, message })
                    }
                    Value::Object(_) => Some(ParallelExtractError {
                        url: string_field(error, &["url", "link"]),
                        message: string_field(error, &["message", "error", "detail"])
                            .unwrap_or_else(|| error.to_string()),
                    }),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}
