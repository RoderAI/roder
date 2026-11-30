use roder_web_search::{
    HttpAuth, HttpSearchClient, HttpSearchProvider, WebSearchProviderConfig, WebSearchProviderKind,
    WebSearchRequest, WebSearchResponse, WebSearchResult, canonical_web_search_schema,
    joined_string_array_items, metadata_without_fields, number_field, string_array_field,
    string_field, usage_from_raw, warnings_from_raw,
};
use serde_json::{Map, Value, json};

pub use crate::extract::{
    ParallelExtractError, ParallelExtractRequest, ParallelExtractResponse, ParallelExtractResult,
    normalize_parallel_extract_response, parallel_extract_request_body,
    parallel_extract_request_id, render_parallel_extract_response,
};

const DEFAULT_BASE_URL: &str = "https://api.parallel.ai";
const DEFAULT_TIMEOUT_SECONDS: u64 = 20;
const API_KEY_HEADER: &str = "x-api-key";
const CORE_FIELDS: &[&str] = &[
    "url",
    "link",
    "source_url",
    "sourceUrl",
    "title",
    "name",
    "headline",
    "snippet",
    "excerpt",
    "text",
    "summary",
    "excerpts",
    "snippets",
    "content",
    "raw_content",
    "rawContent",
    "markdown",
    "full_content",
    "fullContent",
    "published_at",
    "publishedAt",
    "publish_date",
    "publishDate",
    "date",
    "score",
    "relevance",
    "rank_score",
    "rankScore",
    "source",
    "site_name",
    "siteName",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParallelSearchConfig {
    pub api_key: String,
    pub base_url: String,
    pub timeout_seconds: u64,
    pub mode: String,
    pub debug_raw_response: bool,
}

impl ParallelSearchConfig {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_string(),
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            mode: "advanced".to_string(),
            debug_raw_response: false,
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn with_timeout_seconds(mut self, timeout_seconds: u64) -> Self {
        self.timeout_seconds = timeout_seconds;
        self
    }

    pub fn with_mode(mut self, mode: impl Into<String>) -> Self {
        self.mode = mode.into();
        self
    }

    pub fn with_debug_raw_response(mut self, debug_raw_response: bool) -> Self {
        self.debug_raw_response = debug_raw_response;
        self
    }

    pub fn provider_config(&self) -> WebSearchProviderConfig {
        self.provider_config_with_request_id(None)
    }

    pub fn provider_config_with_request_id(
        &self,
        provider_request_id: Option<String>,
    ) -> WebSearchProviderConfig {
        WebSearchProviderConfig {
            provider: WebSearchProviderKind::Parallel,
            api_key_env: Some("PARALLEL_API_KEY".to_string()),
            base_url: self.base_url.trim_end_matches('/').to_string(),
            timeout_seconds: self.timeout_seconds,
            user_agent: "roder-ext-parallel-search/0.1".to_string(),
            debug_raw_response: self.debug_raw_response,
            provider_request_id,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParallelSearchOptions {
    pub search_queries: Vec<String>,
}

impl ParallelSearchOptions {
    pub fn from_tool_arguments(arguments: &Value) -> Self {
        Self {
            search_queries: string_array_field(arguments, "search_queries"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ParallelSearchProvider;

impl HttpSearchProvider for ParallelSearchProvider {
    type Config = ParallelSearchConfig;

    const DISPLAY_NAME: &'static str = "Parallel";
    const EXTENSION_ID: &'static str = "roder-ext-parallel-search";
    const EXTENSION_NAME: &'static str = "Parallel Search";
    const EXTENSION_VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const EXTENSION_DESCRIPTION: &'static str = "Parallel.ai search and URL extract tool provider";
    const TOOL_PROVIDER_ID: &'static str = "parallel-search";
    const TOOL_NAME: &'static str = "parallel_search";
    const TOOL_DESCRIPTION: &'static str = "Search the web with Parallel.ai using an objective and return normalized LLM-optimized excerpts.";
    const REQUIRED_CAPABILITIES: &'static [&'static str] = &["network.web"];

    fn validate_config(config: &Self::Config) -> anyhow::Result<()> {
        if config.api_key.trim().is_empty() {
            anyhow::bail!("Parallel API key is required");
        }
        Ok(())
    }

    fn provider_config(
        config: &Self::Config,
        request_id: Option<String>,
    ) -> WebSearchProviderConfig {
        config.provider_config_with_request_id(request_id)
    }

    fn search_url(config: &Self::Config) -> String {
        format!("{}/v1/search", config.base_url.trim_end_matches('/'))
    }

    fn auth(config: &Self::Config) -> HttpAuth {
        HttpAuth::header(API_KEY_HEADER, &config.api_key)
    }

    fn secrets(_config: &Self::Config) -> Vec<&str> {
        Vec::new()
    }

    fn tool_schema() -> Value {
        let mut schema = canonical_web_search_schema();
        schema["properties"]["search_queries"] = json!({
            "type": "array",
            "items": { "type": "string" },
            "description": "Optional provider-specific keyword searches to run alongside the objective."
        });
        schema
    }

    fn build_body(
        config: &Self::Config,
        request: &WebSearchRequest,
        tool_arguments: Option<&Value>,
    ) -> anyhow::Result<Value> {
        let options = tool_arguments
            .map(ParallelSearchOptions::from_tool_arguments)
            .unwrap_or_default();
        Ok(parallel_request_body(request, config, &options))
    }

    fn parse_response(request: &WebSearchRequest, raw: Value) -> anyhow::Result<WebSearchResponse> {
        normalize_parallel_response(request, raw)
    }

    fn request_id(raw: &Value) -> Option<String> {
        parallel_request_id(raw)
    }
}

#[derive(Debug, Clone)]
pub struct ParallelSearchClient {
    inner: HttpSearchClient<ParallelSearchProvider>,
}

impl ParallelSearchClient {
    pub fn new(config: ParallelSearchConfig) -> anyhow::Result<Self> {
        Ok(Self {
            inner: HttpSearchClient::new(config)?,
        })
    }

    pub fn into_http_client(self) -> HttpSearchClient<ParallelSearchProvider> {
        self.inner
    }

    pub fn http_client(&self) -> &HttpSearchClient<ParallelSearchProvider> {
        &self.inner
    }

    pub async fn search(
        &self,
        request: WebSearchRequest,
        options: ParallelSearchOptions,
    ) -> anyhow::Result<WebSearchResponse> {
        let args = json!({ "search_queries": options.search_queries });
        self.inner.search_with_arguments(request, Some(&args)).await
    }

    pub async fn extract(
        &self,
        request: ParallelExtractRequest,
    ) -> anyhow::Result<ParallelExtractResponse> {
        let url = format!(
            "{}/v1/extract",
            self.inner.config().base_url.trim_end_matches('/')
        );
        let body = parallel_extract_request_body(&request);
        let raw = self.inner.post_endpoint(&url, &body, "extract").await?;
        normalize_parallel_extract_response(raw)
    }
}

pub fn parallel_request_body(
    request: &WebSearchRequest,
    config: &ParallelSearchConfig,
    options: &ParallelSearchOptions,
) -> Value {
    let search_queries = if options.search_queries.is_empty() {
        derive_search_queries(&request.query)
    } else {
        options.search_queries.clone()
    };
    let mode = match config.mode.trim().to_ascii_lowercase().as_str() {
        "turbo" | "fast" => "turbo",
        "basic" | "one-shot" | "oneshot" | "one_shot" => "basic",
        _ => "advanced",
    };
    let mut body = json!({
        "objective": request.query,
        "search_queries": search_queries,
        "mode": mode,
    });
    let mut advanced = Map::new();
    advanced.insert("max_results".to_string(), json!(request.max_results));
    let mut source_policy = Map::new();
    if !request.include_domains.is_empty() {
        source_policy.insert(
            "include_domains".to_string(),
            json!(request.include_domains),
        );
    }
    if !request.exclude_domains.is_empty() {
        source_policy.insert(
            "exclude_domains".to_string(),
            json!(request.exclude_domains),
        );
    }
    if !source_policy.is_empty() {
        advanced.insert("source_policy".to_string(), Value::Object(source_policy));
    }
    if let Some(country) = request
        .country
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        advanced.insert("location".to_string(), json!(country.to_ascii_lowercase()));
    }
    body["advanced_settings"] = Value::Object(advanced);
    body
}

pub fn normalize_parallel_response(
    request: &WebSearchRequest,
    raw: Value,
) -> anyhow::Result<WebSearchResponse> {
    if let Some(message) = parallel_error_message(&raw) {
        anyhow::bail!("{message}");
    }
    let mut results = Vec::new();
    for key in ["results", "search_results", "sources", "data"] {
        if let Some(items) = raw.get(key).and_then(Value::as_array) {
            results.extend(items.iter().filter_map(result_from_value));
        }
    }
    if let Some(items) = raw.as_array() {
        results.extend(items.iter().filter_map(result_from_value));
    }
    if results.is_empty() {
        anyhow::bail!("Parallel search response did not contain any usable results");
    }
    Ok(WebSearchResponse {
        provider: "parallel".to_string(),
        query: request.query.clone(),
        results,
        answer: string_field(&raw, &["answer", "summary"]),
        usage: usage_from_raw(&raw),
        warnings: warnings_from_raw(&raw),
        raw,
    })
}

pub fn parallel_request_id(raw: &Value) -> Option<String> {
    string_field(
        raw,
        &["search_id", "searchId", "request_id", "requestId", "id"],
    )
}

pub fn derive_search_queries(query: &str) -> Vec<String> {
    let words = query
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| word.len() > 2)
        .take(8)
        .collect::<Vec<_>>();
    if words.is_empty() {
        return vec![query.trim().to_string()];
    }
    let mut queries = vec![query.trim().to_string()];
    if words.len() >= 3 {
        queries.push(words.iter().take(4).copied().collect::<Vec<_>>().join(" "));
    }
    if words.len() >= 5 {
        queries.push(
            words
                .iter()
                .skip(2)
                .take(4)
                .copied()
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    dedupe_nonempty(queries).into_iter().take(3).collect()
}

pub(crate) fn parallel_error_message(raw: &Value) -> Option<String> {
    if raw.get("error").is_none() && raw.get("type").and_then(Value::as_str) != Some("error") {
        return None;
    }
    raw.get("error")
        .and_then(|error| string_field(error, &["message"]))
        .or_else(|| string_field(raw, &["message"]))
        .or_else(|| {
            raw.get("error")
                .map(Value::to_string)
                .map(|value| value.trim_matches('"').to_string())
        })
        .or_else(|| Some("Parallel request failed".to_string()))
}

pub(crate) fn dedupe_nonempty(values: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for value in values {
        let value = value.trim().to_string();
        if !value.is_empty() && !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

fn result_from_value(value: &Value) -> Option<WebSearchResult> {
    let url = string_field(value, &["url", "link", "source_url", "sourceUrl"])?;
    Some(WebSearchResult {
        title: string_field(value, &["title", "name", "headline"]),
        url,
        snippet: string_field(value, &["snippet", "excerpt", "text", "summary"])
            .or_else(|| joined_string_array_items(value, &["excerpts", "snippets"])),
        content: string_field(
            value,
            &[
                "content",
                "raw_content",
                "rawContent",
                "markdown",
                "full_content",
                "fullContent",
            ],
        ),
        published_at: string_field(
            value,
            &[
                "published_at",
                "publishedAt",
                "publish_date",
                "publishDate",
                "date",
            ],
        ),
        score: number_field(value, &["score", "relevance", "rank_score", "rankScore"]),
        source: string_field(value, &["source", "site_name", "siteName"]),
        metadata: metadata_without_fields(value, CORE_FIELDS),
    })
}
