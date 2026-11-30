use roder_web_search::{
    HttpAuth, HttpSearchClient, HttpSearchProvider, WebSearchProviderConfig, WebSearchProviderKind,
    WebSearchRequest, WebSearchResponse, WebSearchResult, default_request_id,
    extract_error_message, metadata_without_fields, number_field, string_field, usage_from_raw,
    warnings_from_raw,
};
use serde_json::{Value, json};

const DEFAULT_BASE_URL: &str = "https://api.synthetic.new";
const DEFAULT_TIMEOUT_SECONDS: u64 = 20;
const DEFAULT_SEARCH_PATH: &str = "/v2/search";
const MAX_TEXT_LENGTH: u32 = 1_000;
const CORE_FIELDS: &[&str] = &[
    "url",
    "link",
    "source_url",
    "sourceUrl",
    "title",
    "name",
    "headline",
    "text",
    "snippet",
    "excerpt",
    "summary",
    "content",
    "raw_content",
    "rawContent",
    "markdown",
    "published",
    "published_at",
    "publishedAt",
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
pub struct SyntheticSearchConfig {
    pub api_key: String,
    pub base_url: String,
    pub timeout_seconds: u64,
    pub max_text_length: u32,
    pub debug_raw_response: bool,
}

impl SyntheticSearchConfig {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_string(),
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            max_text_length: MAX_TEXT_LENGTH,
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

    pub fn with_max_text_length(mut self, max_text_length: u32) -> Self {
        self.max_text_length = max_text_length;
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
            provider: WebSearchProviderKind::Synthetic,
            api_key_env: Some("SYNTHETIC_API_KEY".to_string()),
            base_url: self.base_url.trim_end_matches('/').to_string(),
            timeout_seconds: self.timeout_seconds,
            user_agent: "roder-ext-synthetic-search/0.1".to_string(),
            debug_raw_response: self.debug_raw_response,
            provider_request_id,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SyntheticSearchProvider;

pub type SyntheticSearchClient = HttpSearchClient<SyntheticSearchProvider>;

impl HttpSearchProvider for SyntheticSearchProvider {
    type Config = SyntheticSearchConfig;

    const DISPLAY_NAME: &'static str = "Synthetic";
    const EXTENSION_ID: &'static str = "roder-ext-synthetic-search";
    const EXTENSION_NAME: &'static str = "Synthetic Search";
    const EXTENSION_VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const EXTENSION_DESCRIPTION: &'static str = "Synthetic web search tool provider";
    const TOOL_PROVIDER_ID: &'static str = "synthetic-search";
    const TOOL_NAME: &'static str = "synthetic_search";
    const TOOL_DESCRIPTION: &'static str = "Search the web with Synthetic and return normalized URLs, titles, snippets, and optional publication dates.";
    const REQUIRED_CAPABILITIES: &'static [&'static str] =
        &["network.api.synthetic.new", "secret.read.SYNTHETIC_API_KEY"];

    fn validate_config(config: &Self::Config) -> anyhow::Result<()> {
        if config.api_key.trim().is_empty() {
            anyhow::bail!("Synthetic API key is required");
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
        format!(
            "{}{}",
            config.base_url.trim_end_matches('/'),
            DEFAULT_SEARCH_PATH
        )
    }

    fn auth(config: &Self::Config) -> HttpAuth {
        HttpAuth::bearer(&config.api_key)
    }

    fn secrets(_config: &Self::Config) -> Vec<&str> {
        Vec::new()
    }

    fn build_body(
        config: &Self::Config,
        request: &WebSearchRequest,
        _tool_arguments: Option<&Value>,
    ) -> anyhow::Result<Value> {
        Ok(synthetic_request_body(request, config))
    }

    fn parse_response(request: &WebSearchRequest, raw: Value) -> anyhow::Result<WebSearchResponse> {
        normalize_synthetic_response(request, raw)
    }
}

pub fn synthetic_request_body(request: &WebSearchRequest, config: &SyntheticSearchConfig) -> Value {
    let mut body = json!({
        "query": request.query,
        "max_results": request.max_results,
        "max_tokens_per_page": config.max_text_length,
    });
    if !request.include_domains.is_empty() {
        body["include_domains"] = json!(request.include_domains);
    }
    if !request.exclude_domains.is_empty() {
        body["exclude_domains"] = json!(request.exclude_domains);
    }
    body
}

pub fn normalize_synthetic_response(
    request: &WebSearchRequest,
    raw: Value,
) -> anyhow::Result<WebSearchResponse> {
    if let Some(message) = extract_error_message(&raw, "Synthetic search failed") {
        anyhow::bail!("{message}");
    }
    let results = raw
        .get("results")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(result_from_value)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if results.is_empty() {
        anyhow::bail!("Synthetic search response did not contain any usable results");
    }
    Ok(WebSearchResponse {
        provider: "synthetic".to_string(),
        query: string_field(&raw, &["query"]).unwrap_or_else(|| request.query.clone()),
        results,
        answer: None,
        usage: usage_from_raw(&raw),
        warnings: warnings_from_raw(&raw),
        raw,
    })
}

pub fn synthetic_request_id(raw: &Value) -> Option<String> {
    default_request_id(raw)
}

fn result_from_value(value: &Value) -> Option<WebSearchResult> {
    let url = string_field(value, &["url", "link", "source_url", "sourceUrl"])?;
    Some(WebSearchResult {
        title: string_field(value, &["title", "name", "headline"]),
        url,
        snippet: string_field(value, &["text", "snippet", "excerpt", "summary", "content"]),
        content: string_field(value, &["raw_content", "rawContent", "markdown"]),
        published_at: string_field(value, &["published", "published_at", "publishedAt", "date"]),
        score: number_field(value, &["score", "relevance", "rank_score", "rankScore"]),
        source: string_field(value, &["source", "site_name", "siteName"]),
        metadata: metadata_without_fields(value, CORE_FIELDS),
    })
}
