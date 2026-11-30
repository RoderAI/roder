use std::marker::PhantomData;
use std::sync::Arc;

use reqwest::header::HeaderMap;
use roder_api::capabilities::CapabilityRequest;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension, ToolProviderId,
};
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
    ToolSpec,
};
use roder_http_kit::HttpAuth;
use serde_json::{Value, json};

use crate::http::{HttpRequestConfig, WebSearchHttpClient};
use crate::parse::{default_request_id, redact_secrets};
use crate::render::{RenderOptions, render_web_search_response};
use crate::types::{
    ResponseFormat, WebSearchProviderConfig, WebSearchRequest, WebSearchResponse,
    canonical_web_search_schema,
};

/// Wire-level adapter implemented by each HTTP-backed web search provider crate.
/// Shared HTTP execution, secret redaction, tool schema/rendering, contributor
/// registration, and extension manifest wiring live once in `roder-web-search`.
pub trait HttpSearchProvider: Send + Sync + 'static {
    type Config: Send + Sync + Clone + std::fmt::Debug + 'static;

    const DISPLAY_NAME: &'static str;
    const EXTENSION_ID: &'static str;
    const EXTENSION_NAME: &'static str;
    const EXTENSION_VERSION: &'static str;
    const EXTENSION_DESCRIPTION: &'static str;
    const TOOL_PROVIDER_ID: &'static str;
    const TOOL_NAME: &'static str;
    const TOOL_DESCRIPTION: &'static str;
    const REQUIRED_CAPABILITIES: &'static [&'static str];

    fn validate_config(config: &Self::Config) -> anyhow::Result<()>;

    fn provider_config(
        config: &Self::Config,
        request_id: Option<String>,
    ) -> WebSearchProviderConfig;

    fn search_url(config: &Self::Config) -> String;

    fn auth(config: &Self::Config) -> HttpAuth {
        let _ = config;
        HttpAuth::None
    }

    fn headers(config: &Self::Config) -> anyhow::Result<HeaderMap> {
        let _ = config;
        Ok(HeaderMap::new())
    }

    fn secrets(config: &Self::Config) -> Vec<&str>;

    fn build_body(
        config: &Self::Config,
        request: &WebSearchRequest,
        tool_arguments: Option<&Value>,
    ) -> anyhow::Result<Value>;

    fn parse_response(request: &WebSearchRequest, raw: Value) -> anyhow::Result<WebSearchResponse>;

    fn request_id(raw: &Value) -> Option<String> {
        default_request_id(raw)
    }

    fn tool_schema() -> Value {
        canonical_web_search_schema()
    }
}

#[derive(Debug)]
pub struct HttpSearchClient<P: HttpSearchProvider> {
    config: P::Config,
    http: WebSearchHttpClient,
    _marker: PhantomData<fn() -> P>,
}

impl<P: HttpSearchProvider> Clone for HttpSearchClient<P> {
    fn clone(&self) -> Self {
        Self {
            config: self.config.clone(),
            http: self.http.clone(),
            _marker: PhantomData,
        }
    }
}

impl<P: HttpSearchProvider> HttpSearchClient<P> {
    pub fn new(config: P::Config) -> anyhow::Result<Self> {
        P::validate_config(&config)?;
        let provider_config = P::provider_config(&config, None);
        let http = WebSearchHttpClient::new(HttpRequestConfig::from_provider(&provider_config))?;
        Ok(Self {
            config,
            http,
            _marker: PhantomData,
        })
    }

    pub fn config(&self) -> &P::Config {
        &self.config
    }

    pub async fn search(&self, request: WebSearchRequest) -> anyhow::Result<WebSearchResponse> {
        self.search_with_arguments(request, None).await
    }

    pub async fn search_with_arguments(
        &self,
        request: WebSearchRequest,
        tool_arguments: Option<&Value>,
    ) -> anyhow::Result<WebSearchResponse> {
        let request = request.validate_and_normalize()?;
        let body = P::build_body(&self.config, &request, tool_arguments)?;
        let raw = self
            .post_endpoint(&P::search_url(&self.config), &body, "search")
            .await?;
        P::parse_response(&request, raw)
    }

    pub async fn post_endpoint(
        &self,
        url: &str,
        body: &Value,
        operation: &str,
    ) -> anyhow::Result<Value> {
        let auth = P::auth(&self.config);
        let headers = P::headers(&self.config)?;
        self.http
            .post_json_with_auth(url, &auth, headers, body)
            .await
            .map_err(|error| {
                let mut secrets = P::secrets(&self.config);
                if let Some(auth_secret) = auth.secret() {
                    secrets.push(auth_secret);
                }
                anyhow::anyhow!(
                    "{} {operation} request failed: {}",
                    P::DISPLAY_NAME,
                    redact_secrets(&error.to_string(), &secrets)
                )
            })
    }
}

#[derive(Debug)]
pub struct HttpSearchTool<P: HttpSearchProvider> {
    client: HttpSearchClient<P>,
}

impl<P: HttpSearchProvider> Clone for HttpSearchTool<P> {
    fn clone(&self) -> Self {
        Self {
            client: self.client.clone(),
        }
    }
}

impl<P: HttpSearchProvider> HttpSearchTool<P> {
    pub fn new(config: P::Config) -> anyhow::Result<Self> {
        Ok(Self {
            client: HttpSearchClient::new(config)?,
        })
    }

    pub fn from_client(client: HttpSearchClient<P>) -> Self {
        Self { client }
    }
}

#[async_trait::async_trait]
impl<P: HttpSearchProvider> ToolExecutor for HttpSearchTool<P> {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: P::TOOL_NAME.to_string(),
            description: P::TOOL_DESCRIPTION.to_string(),
            parameters: P::tool_schema(),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let request: WebSearchRequest = serde_json::from_value(call.arguments.clone())?;
        let response_format = request.response_format;
        let response = self
            .client
            .search_with_arguments(request, Some(&call.arguments))
            .await?;
        let request_id = P::request_id(&response.raw);
        let provider_config = P::provider_config(self.client.config(), request_id);
        Ok(format_search_tool_result(
            call,
            &response,
            &provider_config,
            response_format,
        ))
    }
}

#[derive(Debug)]
pub struct HttpSearchContributor<P: HttpSearchProvider> {
    tool: Arc<HttpSearchTool<P>>,
}

impl<P: HttpSearchProvider> HttpSearchContributor<P> {
    pub fn new(config: P::Config) -> anyhow::Result<Self> {
        Ok(Self {
            tool: Arc::new(HttpSearchTool::new(config)?),
        })
    }
}

impl<P: HttpSearchProvider> ToolContributor for HttpSearchContributor<P> {
    fn id(&self) -> ToolProviderId {
        P::TOOL_PROVIDER_ID.to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register(self.tool.clone())
    }
}

pub struct HttpSearchExtension<P: HttpSearchProvider> {
    config: P::Config,
    _marker: PhantomData<fn() -> P>,
}

impl<P: HttpSearchProvider> HttpSearchExtension<P> {
    pub fn with_config(config: P::Config) -> Self {
        Self {
            config,
            _marker: PhantomData,
        }
    }

    pub fn config(&self) -> &P::Config {
        &self.config
    }
}

impl<P: HttpSearchProvider> RoderExtension for HttpSearchExtension<P> {
    fn manifest(&self) -> ExtensionManifest {
        let mut builder =
            ExtensionManifest::builder(P::EXTENSION_ID, P::EXTENSION_NAME, P::EXTENSION_VERSION)
                .description(P::EXTENSION_DESCRIPTION)
                .provides(ProvidedService::ToolProvider(
                    P::TOOL_PROVIDER_ID.to_string(),
                ));
        for cap in P::REQUIRED_CAPABILITIES {
            builder = builder.capability(CapabilityRequest::new(*cap));
        }
        builder.build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.tool_contributor(Arc::new(HttpSearchContributor::<P>::new(
            self.config.clone(),
        )?));
        Ok(())
    }
}

pub fn format_search_tool_result(
    call: ToolCall,
    response: &WebSearchResponse,
    provider_config: &WebSearchProviderConfig,
    response_format: ResponseFormat,
) -> ToolResult {
    let mut data = response.data(provider_config);
    data["response_format"] = json!(response_format.as_str());
    ToolResult {
        id: call.id,
        name: call.name,
        text: render_web_search_response(
            response,
            RenderOptions::for_response_format(response_format),
        ),
        data,
        is_error: false,
    }
}
