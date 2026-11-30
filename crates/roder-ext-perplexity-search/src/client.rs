use roder_web_search::{
    HttpAuth, HttpSearchClient, HttpSearchProvider, WebSearchProviderConfig, WebSearchProviderKind,
    WebSearchRequest, WebSearchResponse, WebSearchResult, default_request_id,
    extract_error_message, freshness_name, metadata_without_fields, number_field, string_field,
    usage_from_raw, warnings_from_raw,
};
use serde_json::{Value, json};

const DEFAULT_BASE_URL: &str = "https://api.perplexity.ai";
const DEFAULT_TIMEOUT_SECONDS: u64 = 20;
const CORE_FIELDS: &[&str] = &[
    "url",
    "link",
    "title",
    "name",
    "snippet",
    "description",
    "summary",
    "text",
    "content",
    "date",
    "published_at",
    "publishedAt",
    "published_date",
    "publishedDate",
    "score",
    "relevance",
    "rank_score",
    "rankScore",
    "source",
    "site_name",
    "siteName",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerplexitySearchConfig {
    pub api_key: String,
    pub base_url: String,
    pub timeout_seconds: u64,
    pub debug_raw_response: bool,
}

impl PerplexitySearchConfig {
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
        self.provider_config_with_request_id(None)
    }

    pub fn provider_config_with_request_id(
        &self,
        provider_request_id: Option<String>,
    ) -> WebSearchProviderConfig {
        WebSearchProviderConfig {
            provider: WebSearchProviderKind::Perplexity,
            api_key_env: Some("PERPLEXITY_API_KEY".to_string()),
            base_url: self.base_url.trim_end_matches('/').to_string(),
            timeout_seconds: self.timeout_seconds,
            user_agent: "roder-ext-perplexity-search/0.1".to_string(),
            debug_raw_response: self.debug_raw_response,
            provider_request_id,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PerplexitySearchProvider;

pub type PerplexitySearchClient = HttpSearchClient<PerplexitySearchProvider>;

impl HttpSearchProvider for PerplexitySearchProvider {
    type Config = PerplexitySearchConfig;

    const DISPLAY_NAME: &'static str = "Perplexity";
    const EXTENSION_ID: &'static str = "roder-ext-perplexity-search";
    const EXTENSION_NAME: &'static str = "Perplexity Search";
    const EXTENSION_VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const EXTENSION_DESCRIPTION: &'static str = "Perplexity raw Search API tool provider";
    const TOOL_PROVIDER_ID: &'static str = "perplexity-search";
    const TOOL_NAME: &'static str = "perplexity_search";
    const TOOL_DESCRIPTION: &'static str = "Search the web with Perplexity's raw Search API and return normalized ranked URLs, snippets, dates, citations, and usage metadata.";
    const REQUIRED_CAPABILITIES: &'static [&'static str] = &[
        "network.api.perplexity.ai",
        "secret.read.PERPLEXITY_API_KEY",
    ];

    fn validate_config(config: &Self::Config) -> anyhow::Result<()> {
        if config.api_key.trim().is_empty() {
            anyhow::bail!("Perplexity API key is required");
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
        format!("{}/search", config.base_url.trim_end_matches('/'))
    }

    fn auth(config: &Self::Config) -> HttpAuth {
        HttpAuth::bearer(&config.api_key)
    }

    fn secrets(_config: &Self::Config) -> Vec<&str> {
        Vec::new()
    }

    fn build_body(
        _config: &Self::Config,
        request: &WebSearchRequest,
        _tool_arguments: Option<&Value>,
    ) -> anyhow::Result<Value> {
        perplexity_request_body(request)
    }

    fn parse_response(request: &WebSearchRequest, raw: Value) -> anyhow::Result<WebSearchResponse> {
        normalize_perplexity_response(request, raw)
    }
}

pub fn perplexity_request_body(request: &WebSearchRequest) -> anyhow::Result<Value> {
    if !request.include_domains.is_empty() && !request.exclude_domains.is_empty() {
        anyhow::bail!(
            "Perplexity search_domain_filter supports either include_domains or exclude_domains, not both"
        );
    }
    let mut body = json!({
        "query": request.query,
        "max_results": request.max_results,
    });
    if !request.include_domains.is_empty() {
        body["search_domain_filter"] = json!(request.include_domains);
    } else if !request.exclude_domains.is_empty() {
        body["search_domain_filter"] = json!(
            request
                .exclude_domains
                .iter()
                .map(|domain| format!("-{domain}"))
                .collect::<Vec<_>>()
        );
    }
    if let Some(recency) = freshness_name(request.freshness) {
        body["search_recency_filter"] = json!(recency);
    }
    if let Some(country) = request.country.as_deref() {
        body["country"] = json!(country);
    }
    Ok(body)
}

pub fn normalize_perplexity_response(
    request: &WebSearchRequest,
    raw: Value,
) -> anyhow::Result<WebSearchResponse> {
    if let Some(message) = extract_error_message(&raw, "Perplexity search failed") {
        anyhow::bail!("{message}");
    }
    let mut results = Vec::new();
    collect_results(&raw, &mut results);
    if results.is_empty() {
        anyhow::bail!("Perplexity search response did not contain any usable results");
    }
    Ok(WebSearchResponse {
        provider: "perplexity".to_string(),
        query: string_field(&raw, &["query"]).unwrap_or_else(|| request.query.clone()),
        results,
        answer: None,
        usage: usage_from_raw(&raw),
        warnings: warnings_from_raw(&raw),
        raw,
    })
}

pub fn perplexity_request_id(raw: &Value) -> Option<String> {
    default_request_id(raw)
}

fn collect_results(value: &Value, results: &mut Vec<WebSearchResult>) {
    if let Some(array) = value.as_array() {
        results.extend(array.iter().filter_map(result_from_value));
        return;
    }
    for key in [
        "results",
        "search_results",
        "searchResults",
        "web_results",
        "webResults",
        "data",
    ] {
        if let Some(array) = value.get(key).and_then(Value::as_array) {
            results.extend(array.iter().filter_map(result_from_value));
        }
    }
}

fn result_from_value(value: &Value) -> Option<WebSearchResult> {
    let url = string_field(value, &["url", "link"])?;
    Some(WebSearchResult {
        title: string_field(value, &["title", "name"]),
        url,
        snippet: string_field(
            value,
            &["snippet", "description", "summary", "text", "content"],
        ),
        content: None,
        published_at: string_field(
            value,
            &[
                "date",
                "published_at",
                "publishedAt",
                "published_date",
                "publishedDate",
            ],
        ),
        score: number_field(value, &["score", "relevance", "rank_score", "rankScore"]),
        source: string_field(value, &["source", "site_name", "siteName"]),
        metadata: metadata_without_fields(value, CORE_FIELDS),
    })
}
