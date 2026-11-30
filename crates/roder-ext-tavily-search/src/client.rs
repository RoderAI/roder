use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use roder_web_search::{
    HttpAuth, HttpSearchClient, HttpSearchProvider, WebSearchProviderConfig, WebSearchProviderKind,
    WebSearchRequest, WebSearchResponse, WebSearchResult, default_request_id,
    extract_error_message, freshness_name, metadata_without_fields, non_empty, number_field,
    string_field, usage_from_raw, warnings_from_raw,
};
use serde_json::{Value, json};

const DEFAULT_BASE_URL: &str = "https://api.tavily.com";
const DEFAULT_TIMEOUT_SECONDS: u64 = 20;
const PROJECT_HEADER: &str = "x-project-id";
const CORE_FIELDS: &[&str] = &[
    "url",
    "link",
    "title",
    "name",
    "content",
    "snippet",
    "description",
    "raw_content",
    "rawContent",
    "published_date",
    "publishedDate",
    "date",
    "score",
    "relevance_score",
    "relevanceScore",
    "source",
    "site_name",
    "siteName",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TavilySearchConfig {
    pub api_key: String,
    pub project_id: Option<String>,
    pub base_url: String,
    pub timeout_seconds: u64,
    pub search_depth: String,
    pub include_answer: bool,
    pub debug_raw_response: bool,
}

impl TavilySearchConfig {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            project_id: None,
            base_url: DEFAULT_BASE_URL.to_string(),
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            search_depth: "basic".to_string(),
            include_answer: true,
            debug_raw_response: false,
        }
    }

    pub fn with_project_id(mut self, project_id: impl Into<String>) -> Self {
        self.project_id = non_empty(&project_id.into());
        self
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn with_timeout_seconds(mut self, timeout_seconds: u64) -> Self {
        self.timeout_seconds = timeout_seconds;
        self
    }

    pub fn with_search_depth(mut self, search_depth: impl Into<String>) -> Self {
        self.search_depth = search_depth.into();
        self
    }

    pub fn with_include_answer(mut self, include_answer: bool) -> Self {
        self.include_answer = include_answer;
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
            provider: WebSearchProviderKind::Tavily,
            api_key_env: Some("TAVILY_API_KEY".to_string()),
            base_url: self.base_url.trim_end_matches('/').to_string(),
            timeout_seconds: self.timeout_seconds,
            user_agent: "roder-ext-tavily-search/0.1".to_string(),
            debug_raw_response: self.debug_raw_response,
            provider_request_id,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TavilySearchProvider;

pub type TavilySearchClient = HttpSearchClient<TavilySearchProvider>;

impl HttpSearchProvider for TavilySearchProvider {
    type Config = TavilySearchConfig;

    const DISPLAY_NAME: &'static str = "Tavily";
    const EXTENSION_ID: &'static str = "roder-ext-tavily-search";
    const EXTENSION_NAME: &'static str = "Tavily Search";
    const EXTENSION_VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const EXTENSION_DESCRIPTION: &'static str = "Tavily web search tool provider";
    const TOOL_PROVIDER_ID: &'static str = "tavily-search";
    const TOOL_NAME: &'static str = "tavily_search";
    const TOOL_DESCRIPTION: &'static str = "Search the web with Tavily and return normalized answers, URLs, snippets, scores, and optional raw page content.";
    const REQUIRED_CAPABILITIES: &'static [&'static str] =
        &["network.api.tavily.com", "secret.read.TAVILY_API_KEY"];

    fn validate_config(config: &Self::Config) -> anyhow::Result<()> {
        if config.api_key.trim().is_empty() {
            anyhow::bail!("Tavily API key is required");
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

    fn headers(config: &Self::Config) -> anyhow::Result<HeaderMap> {
        let mut headers = HeaderMap::new();
        if let Some(project_id) = config.project_id.as_deref() {
            headers.insert(
                HeaderName::from_static(PROJECT_HEADER),
                HeaderValue::from_str(project_id)?,
            );
        }
        Ok(headers)
    }

    fn secrets(config: &Self::Config) -> Vec<&str> {
        config.project_id.as_deref().into_iter().collect()
    }

    fn build_body(
        config: &Self::Config,
        request: &WebSearchRequest,
        _tool_arguments: Option<&Value>,
    ) -> anyhow::Result<Value> {
        Ok(tavily_request_body(request, config))
    }

    fn parse_response(request: &WebSearchRequest, raw: Value) -> anyhow::Result<WebSearchResponse> {
        normalize_tavily_response(request, raw)
    }
}

pub fn tavily_request_body(request: &WebSearchRequest, config: &TavilySearchConfig) -> Value {
    let depth = match config.search_depth.trim().to_ascii_lowercase().as_str() {
        "advanced" => "advanced",
        _ => "basic",
    };
    let mut body = json!({
        "query": request.query,
        "max_results": request.max_results,
        "search_depth": depth,
        "include_answer": config.include_answer,
        "include_raw_content": request.include_content,
        "include_usage": true,
    });
    if let Some(time_range) = freshness_name(request.freshness) {
        body["time_range"] = json!(time_range);
    }
    if !request.include_domains.is_empty() {
        body["include_domains"] = json!(request.include_domains);
    }
    if !request.exclude_domains.is_empty() {
        body["exclude_domains"] = json!(request.exclude_domains);
    }
    if let Some(country) = request.country.as_deref() {
        body["country"] = json!(country);
    }
    body
}

pub fn normalize_tavily_response(
    request: &WebSearchRequest,
    raw: Value,
) -> anyhow::Result<WebSearchResponse> {
    if let Some(message) = extract_error_message(&raw, "Tavily search failed") {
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
        anyhow::bail!("Tavily search response did not contain any usable results");
    }
    let answer = match raw.get("answer") {
        Some(Value::String(answer)) => non_empty(answer),
        Some(value @ Value::Object(_)) => {
            string_field(value, &["text", "answer", "content", "summary"])
        }
        _ => string_field(&raw, &["summary"]),
    };
    Ok(WebSearchResponse {
        provider: "tavily".to_string(),
        query: string_field(&raw, &["query"]).unwrap_or_else(|| request.query.clone()),
        results,
        answer,
        usage: usage_from_raw(&raw),
        warnings: warnings_from_raw(&raw),
        raw,
    })
}

pub fn tavily_request_id(raw: &Value) -> Option<String> {
    default_request_id(raw)
}

fn result_from_value(value: &Value) -> Option<WebSearchResult> {
    let url = string_field(value, &["url", "link"])?;
    Some(WebSearchResult {
        title: string_field(value, &["title", "name"]),
        url,
        snippet: string_field(value, &["content", "snippet", "description"]),
        content: string_field(value, &["raw_content", "rawContent"]),
        published_at: string_field(value, &["published_date", "publishedDate", "date"]),
        score: number_field(value, &["score", "relevance_score", "relevanceScore"]),
        source: string_field(value, &["source", "site_name", "siteName"]),
        metadata: metadata_without_fields(value, CORE_FIELDS),
    })
}
