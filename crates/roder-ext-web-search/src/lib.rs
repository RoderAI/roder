use std::sync::Arc;

use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension, ToolProviderId,
};
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
    ToolSpec,
};
#[cfg(feature = "firecrawl")]
use roder_ext_firecrawl_search::{FirecrawlSearchClient, FirecrawlSearchConfig};
#[cfg(feature = "parallel")]
use roder_ext_parallel_search::{
    ParallelSearchClient, ParallelSearchConfig, ParallelSearchOptions,
};
#[cfg(feature = "perplexity")]
use roder_ext_perplexity_search::{PerplexitySearchClient, PerplexitySearchConfig};
#[cfg(feature = "synthetic")]
use roder_ext_synthetic_search::{SyntheticSearchClient, SyntheticSearchConfig};
use roder_ext_tavily_search::{TavilySearchClient, TavilySearchConfig};
use roder_web_search::{WebSearchRequest, canonical_web_search_schema, format_search_tool_result};

pub const WEB_SEARCH_TOOL_NAME: &str = "web_search";
const DEFAULT_MAX_RESULTS: u8 = 5;
const MAX_RESULTS_LIMIT: u8 = 20;

#[derive(Debug, Clone)]
pub enum WebSearchRouterProvider {
    #[cfg(feature = "firecrawl")]
    Firecrawl(FirecrawlSearchConfig),
    #[cfg(feature = "perplexity")]
    Perplexity(PerplexitySearchConfig),
    Tavily(TavilySearchConfig),
    #[cfg(feature = "parallel")]
    Parallel(ParallelSearchConfig),
    #[cfg(feature = "synthetic")]
    Synthetic(SyntheticSearchConfig),
}

impl WebSearchRouterProvider {
    pub fn id(&self) -> &'static str {
        match self {
            #[cfg(feature = "firecrawl")]
            Self::Firecrawl(_) => "firecrawl",
            #[cfg(feature = "perplexity")]
            Self::Perplexity(_) => "perplexity",
            Self::Tavily(_) => "tavily",
            #[cfg(feature = "parallel")]
            Self::Parallel(_) => "parallel",
            #[cfg(feature = "synthetic")]
            Self::Synthetic(_) => "synthetic",
        }
    }
}

#[derive(Debug, Clone)]
pub struct WebSearchRouterConfig {
    pub provider: WebSearchRouterProvider,
    pub max_results: u8,
}

impl WebSearchRouterConfig {
    pub fn new(provider: WebSearchRouterProvider) -> Self {
        Self {
            provider,
            max_results: DEFAULT_MAX_RESULTS,
        }
    }

    pub fn with_max_results(mut self, max_results: u8) -> Self {
        self.max_results = max_results.clamp(1, MAX_RESULTS_LIMIT);
        self
    }
}

pub struct WebSearchRouterExtension {
    config: WebSearchRouterConfig,
}

impl WebSearchRouterExtension {
    pub fn new(config: WebSearchRouterConfig) -> Self {
        Self { config }
    }
}

impl RoderExtension for WebSearchRouterExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest::builder(
            "roder-ext-web-search",
            "Web Search Router",
            env!("CARGO_PKG_VERSION"),
        )
        .description(format!(
            "Canonical web_search router backed by {}",
            self.config.provider.id()
        ))
        .provides(ProvidedService::ToolProvider("web-search".to_string()))
        .network_capability("web")
        .build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.tool_contributor(Arc::new(WebSearchRouterContributor::new(
            self.config.clone(),
        )?));
        Ok(())
    }
}

#[derive(Debug)]
struct WebSearchRouterContributor {
    tool: Arc<WebSearchRouterTool>,
}

impl WebSearchRouterContributor {
    fn new(config: WebSearchRouterConfig) -> anyhow::Result<Self> {
        Ok(Self {
            tool: Arc::new(WebSearchRouterTool::new(config)?),
        })
    }
}

impl ToolContributor for WebSearchRouterContributor {
    fn id(&self) -> ToolProviderId {
        "web-search".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register(self.tool.clone())
    }
}

#[derive(Debug, Clone)]
struct WebSearchRouterTool {
    backend: WebSearchBackend,
    provider_id: &'static str,
    max_results: u8,
}

impl WebSearchRouterTool {
    fn new(config: WebSearchRouterConfig) -> anyhow::Result<Self> {
        let max_results = config.max_results.clamp(1, MAX_RESULTS_LIMIT);
        let provider_id = config.provider.id();
        let backend = match config.provider {
            #[cfg(feature = "firecrawl")]
            WebSearchRouterProvider::Firecrawl(config) => {
                WebSearchBackend::Firecrawl(FirecrawlSearchClient::new(config.clone())?, config)
            }
            #[cfg(feature = "perplexity")]
            WebSearchRouterProvider::Perplexity(config) => {
                WebSearchBackend::Perplexity(PerplexitySearchClient::new(config.clone())?, config)
            }
            WebSearchRouterProvider::Tavily(config) => {
                WebSearchBackend::Tavily(TavilySearchClient::new(config.clone())?, config)
            }
            #[cfg(feature = "parallel")]
            WebSearchRouterProvider::Parallel(config) => {
                WebSearchBackend::Parallel(ParallelSearchClient::new(config.clone())?, config)
            }
            #[cfg(feature = "synthetic")]
            WebSearchRouterProvider::Synthetic(config) => {
                WebSearchBackend::Synthetic(SyntheticSearchClient::new(config.clone())?, config)
            }
        };
        Ok(Self {
            backend,
            provider_id,
            max_results,
        })
    }
}

#[derive(Debug, Clone)]
enum WebSearchBackend {
    #[cfg(feature = "firecrawl")]
    Firecrawl(FirecrawlSearchClient, FirecrawlSearchConfig),
    #[cfg(feature = "perplexity")]
    Perplexity(PerplexitySearchClient, PerplexitySearchConfig),
    Tavily(TavilySearchClient, TavilySearchConfig),
    #[cfg(feature = "parallel")]
    Parallel(ParallelSearchClient, ParallelSearchConfig),
    #[cfg(feature = "synthetic")]
    Synthetic(SyntheticSearchClient, SyntheticSearchConfig),
}

#[async_trait::async_trait]
impl ToolExecutor for WebSearchRouterTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: WEB_SEARCH_TOOL_NAME.to_string(),
            description: format!(
                "Search the web with the configured {} provider and return normalized URLs, snippets, answer text, and usage metadata.",
                self.provider_id
            ),
            parameters: canonical_web_search_schema(),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let mut request: WebSearchRequest = serde_json::from_value(call.arguments.clone())?;
        if call.arguments.get("max_results").is_none() {
            request.max_results = self.max_results;
        }
        let response_format = request.response_format;

        let (response, provider_config) = match &self.backend {
            #[cfg(feature = "firecrawl")]
            WebSearchBackend::Firecrawl(client, config) => {
                let response = client.search(request).await?;
                (response, config.provider_config())
            }
            #[cfg(feature = "perplexity")]
            WebSearchBackend::Perplexity(client, config) => {
                let response = client.search(request).await?;
                let request_id =
                    roder_ext_perplexity_search::client::perplexity_request_id(&response.raw);
                (response, config.provider_config_with_request_id(request_id))
            }
            WebSearchBackend::Tavily(client, config) => {
                let response = client.search(request).await?;
                let request_id = roder_ext_tavily_search::client::tavily_request_id(&response.raw);
                (response, config.provider_config_with_request_id(request_id))
            }
            #[cfg(feature = "parallel")]
            WebSearchBackend::Parallel(client, config) => {
                let options = ParallelSearchOptions::from_tool_arguments(&call.arguments);
                let response = client.search(request, options).await?;
                let request_id =
                    roder_ext_parallel_search::client::parallel_request_id(&response.raw);
                (response, config.provider_config_with_request_id(request_id))
            }
            #[cfg(feature = "synthetic")]
            WebSearchBackend::Synthetic(client, config) => {
                let response = client.search(request).await?;
                let request_id =
                    roder_ext_synthetic_search::client::synthetic_request_id(&response.raw);
                (response, config.provider_config_with_request_id(request_id))
            }
        };
        Ok(format_search_tool_result(
            call,
            &response,
            &provider_config,
            response_format,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_web_search::{ResponseFormat, WebSearchProviderConfig, WebSearchProviderKind};

    #[test]
    fn response_format_controls_web_search_result_text() {
        let mut response = roder_web_search::testing::sample_response();
        response.answer = Some("answer ".repeat(1_200));
        response.results[0].snippet = Some("snippet ".repeat(800));
        let config =
            WebSearchProviderConfig::new(WebSearchProviderKind::Parallel, "https://api.example");
        let call = ToolCall {
            id: "call-web".to_string(),
            name: WEB_SEARCH_TOOL_NAME.to_string(),
            raw_arguments: "{}".to_string(),
            arguments: serde_json::json!({}),
            thread_id: "thread-a".to_string(),
            turn_id: "turn-a".to_string(),
        };

        let concise =
            format_search_tool_result(call.clone(), &response, &config, ResponseFormat::Concise);
        let detailed =
            format_search_tool_result(call, &response, &config, ResponseFormat::Detailed);

        assert_eq!(concise.data["response_format"], "concise");
        assert_eq!(detailed.data["response_format"], "detailed");
        assert!(concise.text.len() < detailed.text.len());
        assert!(concise.text.contains("..."));
    }

    #[cfg(feature = "synthetic")]
    #[tokio::test]
    async fn router_routes_to_synthetic_backend() {
        use roder_api::policy_mode::PolicyMode;
        use roder_web_search::testing::{MockResponse, MockSearchServer};
        use serde_json::json;

        let server = MockSearchServer::start(vec![MockResponse::json(
            200,
            json!({
                "request_id": "req-router",
                "results": [{
                    "url": "https://example.com/roder",
                    "title": "Roder",
                    "text": "Roder result"
                }]
            }),
        )])
        .await;
        let tool = WebSearchRouterTool::new(WebSearchRouterConfig {
            provider: WebSearchRouterProvider::Synthetic(
                SyntheticSearchConfig::new("secret-test-key").with_base_url(server.base_url()),
            ),
            max_results: 3,
        })
        .unwrap();
        let result = tool
            .execute(
                ToolExecutionContext::new("thread-1", "turn-1", PolicyMode::Default),
                ToolCall {
                    id: "call-router".to_string(),
                    name: WEB_SEARCH_TOOL_NAME.to_string(),
                    raw_arguments: "{}".to_string(),
                    arguments: json!({ "query": "roder" }),
                    thread_id: "thread-1".to_string(),
                    turn_id: "turn-1".to_string(),
                },
            )
            .await
            .unwrap();

        assert_eq!(result.name, "web_search");
        assert!(result.text.contains("https://example.com/roder"));
        assert_eq!(result.data["provider"], "synthetic");
        assert_eq!(result.data["provider_request_id"], "req-router");
    }
}
