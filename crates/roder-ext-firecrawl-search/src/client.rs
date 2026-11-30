use roder_web_search::{
    HttpAuth, HttpSearchClient, HttpSearchProvider, WebSearchProviderConfig, WebSearchProviderKind,
    WebSearchRequest, WebSearchResponse, WebSearchResult, metadata_without_fields, number_field,
    string_field, usage_from_raw, warnings_from_raw,
};
use serde_json::{Value, json};

const DEFAULT_BASE_URL: &str = "https://api.firecrawl.dev";
const DEFAULT_TIMEOUT_SECONDS: u64 = 20;
const CORE_FIELDS: &[&str] = &[
    "url",
    "link",
    "sourceUrl",
    "source_url",
    "pageUrl",
    "imageUrl",
    "image_url",
    "title",
    "name",
    "headline",
    "description",
    "snippet",
    "text",
    "excerpt",
    "summary",
    "caption",
    "markdown",
    "content",
    "raw_content",
    "publishedDate",
    "published_date",
    "publishedAt",
    "published_at",
    "date",
    "score",
    "relevance",
    "rankScore",
    "source",
    "siteName",
    "site_name",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirecrawlSearchConfig {
    pub api_key: String,
    pub base_url: String,
    pub timeout_seconds: u64,
    pub debug_raw_response: bool,
}

impl FirecrawlSearchConfig {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_string(),
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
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

    pub fn with_debug_raw_response(mut self, debug_raw_response: bool) -> Self {
        self.debug_raw_response = debug_raw_response;
        self
    }

    pub fn provider_config(&self) -> WebSearchProviderConfig {
        WebSearchProviderConfig {
            provider: WebSearchProviderKind::Firecrawl,
            api_key_env: Some("FIRECRAWL_API_KEY".to_string()),
            base_url: self.base_url.trim_end_matches('/').to_string(),
            timeout_seconds: self.timeout_seconds,
            user_agent: "roder-ext-firecrawl-search/0.1".to_string(),
            debug_raw_response: self.debug_raw_response,
            provider_request_id: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FirecrawlSearchProvider;

pub type FirecrawlSearchClient = HttpSearchClient<FirecrawlSearchProvider>;

impl HttpSearchProvider for FirecrawlSearchProvider {
    type Config = FirecrawlSearchConfig;

    const DISPLAY_NAME: &'static str = "Firecrawl";
    const EXTENSION_ID: &'static str = "roder-ext-firecrawl-search";
    const EXTENSION_NAME: &'static str = "Firecrawl Search";
    const EXTENSION_VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const EXTENSION_DESCRIPTION: &'static str = "Firecrawl web search tool provider";
    const TOOL_PROVIDER_ID: &'static str = "firecrawl-search";
    const TOOL_NAME: &'static str = "firecrawl_search";
    const TOOL_DESCRIPTION: &'static str = "Search the web with Firecrawl and return normalized URLs, snippets, and optional page markdown.";
    const REQUIRED_CAPABILITIES: &'static [&'static str] =
        &["network.api.firecrawl.dev", "secret.read.FIRECRAWL_API_KEY"];

    fn validate_config(config: &Self::Config) -> anyhow::Result<()> {
        if config.api_key.trim().is_empty() {
            anyhow::bail!("Firecrawl API key is required");
        }
        Ok(())
    }

    fn provider_config(
        config: &Self::Config,
        _request_id: Option<String>,
    ) -> WebSearchProviderConfig {
        config.provider_config()
    }

    fn search_url(config: &Self::Config) -> String {
        format!("{}/v2/search", config.base_url.trim_end_matches('/'))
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
        Ok(firecrawl_request_body(request, config.timeout_seconds))
    }

    fn parse_response(request: &WebSearchRequest, raw: Value) -> anyhow::Result<WebSearchResponse> {
        normalize_firecrawl_response(request, raw)
    }

    fn request_id(_raw: &Value) -> Option<String> {
        None
    }
}

pub fn firecrawl_request_body(request: &WebSearchRequest, timeout_seconds: u64) -> Value {
    let mut body = json!({
        "query": request.query,
        "limit": request.max_results,
        "timeout": timeout_seconds.saturating_mul(1_000),
    });
    if !request.include_domains.is_empty() {
        body["includeDomains"] = json!(request.include_domains);
    }
    if !request.exclude_domains.is_empty() {
        body["excludeDomains"] = json!(request.exclude_domains);
    }
    if request.include_content {
        body["scrapeOptions"] = json!({ "formats": ["markdown"] });
    }
    body
}

pub fn normalize_firecrawl_response(
    request: &WebSearchRequest,
    raw: Value,
) -> anyhow::Result<WebSearchResponse> {
    if raw.get("success").and_then(Value::as_bool) == Some(false) {
        let message = raw
            .get("error")
            .and_then(Value::as_str)
            .or_else(|| raw.get("message").and_then(Value::as_str))
            .unwrap_or("Firecrawl search failed");
        anyhow::bail!("{message}");
    }
    let mut results = Vec::new();
    collect_results(&raw, &mut results);
    if results.is_empty() {
        anyhow::bail!("Firecrawl search response did not contain any usable results");
    }
    Ok(WebSearchResponse {
        provider: "firecrawl".to_string(),
        query: request.query.clone(),
        results,
        answer: string_field(&raw, &["answer", "summary"]),
        usage: usage_from_raw(&raw),
        warnings: warnings_from_raw(&raw),
        raw,
    })
}

fn collect_results(value: &Value, results: &mut Vec<WebSearchResult>) {
    if let Some(array) = value.as_array() {
        results.extend(array.iter().filter_map(result_from_value));
        return;
    }
    for key in [
        "data", "results", "web", "search", "organic", "news", "images", "research",
    ] {
        if let Some(array) = value.get(key).and_then(Value::as_array) {
            results.extend(array.iter().filter_map(result_from_value));
        }
    }
}

fn result_from_value(value: &Value) -> Option<WebSearchResult> {
    let url = string_field(
        value,
        &[
            "url",
            "link",
            "sourceUrl",
            "source_url",
            "pageUrl",
            "imageUrl",
            "image_url",
        ],
    )?;
    Some(WebSearchResult {
        title: string_field(value, &["title", "name", "headline"]),
        url,
        snippet: string_field(
            value,
            &[
                "description",
                "snippet",
                "text",
                "excerpt",
                "summary",
                "caption",
            ],
        ),
        content: string_field(value, &["markdown", "content", "raw_content"]),
        published_at: string_field(
            value,
            &[
                "publishedDate",
                "published_date",
                "publishedAt",
                "published_at",
                "date",
            ],
        ),
        score: number_field(value, &["score", "relevance", "rankScore"]),
        source: string_field(value, &["source", "siteName", "site_name"]),
        metadata: metadata_without_fields(value, CORE_FIELDS),
    })
}
