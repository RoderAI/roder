//! Core [`OpenAiResponsesEngine`] implementation and `InferenceEngine` adapter.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use roder_api::catalog::{
    PROVIDER_CODEX, PROVIDER_FIREWORKS, PROVIDER_OPENAI, PROVIDER_OPENROUTER, models_for_provider,
};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, HostedWebSearchMode, InferenceCapabilities, InferenceEngine,
    InferenceEventStream, InferenceProviderContext, InferenceProviderMetadata,
    InferenceTurnContext, ModelDescriptor,
};
use roder_api::provider_capabilities::{RemoteCompaction, ResponsesProviderCapabilities};
use serde_json::{Value, json};

use crate::client_search::{ClientToolSearchContext, client_search_definitions};
use crate::computer::validate_computer_request;
use crate::dialect::{
    FireworksDialect, OpenAiDialect, OpenRouterDialect, ResponsesDialect, dialect_for_provider,
};
use crate::model_cache::{
    cache_ttl, cached_models, discover_models_for_provider, force_refresh_requested,
    save_cached_models,
};
use crate::native_compaction;
use crate::openrouter_routing::OpenRouterRouting;
use crate::request_mapping::{RequestMappingOptions, map_request_with_options};
use crate::response_stream::stream_responses_sse_with_options;
use crate::response_transport::{
    codex_turn_state_key, is_codex_backend_url, send_responses_request_with_codex_state,
};
use crate::response_websocket::{WebsocketTarget, try_websocket_stream, websocket_requested};
use crate::tool_definitions::openai_provider_native_tool_search;

pub struct OpenAiResponsesEngine {
    pub(crate) api_key: Option<String>,
    pub(crate) provider_id: String,
    pub(crate) display_name: String,
    pub(crate) base_url: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) dialect: Arc<dyn ResponsesDialect>,
    discover_models: bool,
    refresh_in_flight: Arc<AtomicBool>,
    openrouter_routing: Option<OpenRouterRouting>,
    service_tier: Option<String>,
    provider_capabilities: ResponsesProviderCapabilities,
    /// A custom provider's configured `context_window`; it replaces the
    /// window discovered from `/models` in this engine's model metadata.
    context_window: Option<u32>,
}

impl OpenAiResponsesEngine {
    pub fn new(api_key: Option<String>) -> Self {
        Self::new_with_provider_id(api_key, PROVIDER_OPENAI)
    }

    pub fn new_with_provider_id(api_key: Option<String>, provider_id: impl Into<String>) -> Self {
        Self::new_with_config(
            api_key,
            provider_id,
            "https://api.openai.com/v1",
            Vec::new(),
        )
    }

    pub fn new_with_config(
        api_key: Option<String>,
        provider_id: impl Into<String>,
        base_url: impl Into<String>,
        headers: Vec<(String, String)>,
    ) -> Self {
        let provider_id = provider_id.into();
        let dialect = static_dialect_arc(&provider_id);
        let display_name = dialect.default_display_name().to_string();
        let openrouter_routing =
            (provider_id == PROVIDER_OPENROUTER).then(OpenRouterRouting::default);
        Self {
            api_key,
            provider_id,
            display_name,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            headers,
            dialect,
            discover_models: false,
            refresh_in_flight: Arc::new(AtomicBool::new(false)),
            service_tier: None,
            openrouter_routing,
            provider_capabilities: Default::default(),
            context_window: None,
        }
    }

    pub fn new_openrouter_provider(
        api_key: Option<String>,
        base_url: impl Into<String>,
        headers: Vec<(String, String)>,
    ) -> Self {
        Self {
            api_key,
            provider_id: PROVIDER_OPENROUTER.to_string(),
            display_name: OpenRouterDialect.default_display_name().to_string(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            headers,
            dialect: Arc::new(OpenRouterDialect),
            discover_models: true,
            refresh_in_flight: Arc::new(AtomicBool::new(false)),
            service_tier: None,
            openrouter_routing: Some(OpenRouterRouting::default()),
            provider_capabilities: Default::default(),
            context_window: None,
        }
    }

    /// Replace the price-first default routing of an OpenRouter engine. Has no
    /// effect on other providers.
    pub fn with_openrouter_routing(mut self, routing: OpenRouterRouting) -> Self {
        if self.provider_id == PROVIDER_OPENROUTER {
            self.openrouter_routing = Some(routing);
        }
        self
    }

    pub fn new_fireworks_provider(api_key: Option<String>, base_url: impl Into<String>) -> Self {
        Self {
            api_key,
            provider_id: PROVIDER_FIREWORKS.to_string(),
            display_name: FireworksDialect.default_display_name().to_string(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            headers: Vec::new(),
            dialect: Arc::new(FireworksDialect),
            provider_capabilities: Default::default(),
            context_window: None,
            discover_models: true,
            refresh_in_flight: Arc::new(AtomicBool::new(false)),
            service_tier: None,
            openrouter_routing: None,
        }
    }

    pub fn new_custom_provider(
        api_key: Option<String>,
        provider_id: impl Into<String>,
        display_name: impl Into<String>,
        base_url: impl Into<String>,
        capabilities: ResponsesProviderCapabilities,
    ) -> Self {
        Self {
            api_key,
            provider_id: provider_id.into(),
            display_name: display_name.into(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            headers: Vec::new(),
            dialect: Arc::new(OpenAiDialect),
            discover_models: true,
            refresh_in_flight: Arc::new(AtomicBool::new(false)),
            service_tier: None,
            openrouter_routing: None,
            provider_capabilities: capabilities,
            context_window: None,
        }
    }

    /// Report `context_window` as every model's window, for a custom endpoint
    /// whose deployed limit differs from what its `/models` advertises.
    pub fn with_context_window(mut self, context_window: Option<u32>) -> Self {
        self.context_window = context_window.filter(|window| *window > 0);
        self
    }

    /// Override the Responses dialect used by this engine.
    pub fn with_dialect(mut self, dialect: Arc<dyn ResponsesDialect>) -> Self {
        self.dialect = dialect;
        self
    }

    /// Set the default OpenAI API service tier, such as `ultrafast`.
    /// Per-request runtime hints take precedence. Other providers are unaffected.
    pub fn with_service_tier(mut self, service_tier: Option<String>) -> Self {
        if self
            .dialect
            .supports_default_service_tier(&self.provider_id)
        {
            self.service_tier = service_tier
                .map(|tier| tier.trim().to_string())
                .filter(|tier| !tier.is_empty());
        }
        self
    }

    pub(crate) fn apply_service_tier(&self, body: &mut Value) {
        if body.get("service_tier").is_none()
            && let Some(tier) = &self.service_tier
        {
            body["service_tier"] = json!(tier);
        }
    }

    /// Protocol support is independent of the mandatory-native policy used for
    /// first-party providers. Custom endpoints can opt in and retain fallback.
    pub fn supports_native_compaction(&self) -> bool {
        match self.provider_capabilities.remote_compaction {
            Some(RemoteCompaction::V2) => true,
            Some(RemoteCompaction::Unsupported) => false,
            None => self.requires_native_compaction(),
        }
    }

    pub(crate) fn apply_provider_capabilities(&self, request: &mut AgentInferenceRequest) {
        if self.provider_capabilities.external_web_access == Some(false)
            && request.runtime.hosted_web_search.mode == HostedWebSearchMode::Live
        {
            request.runtime.hosted_web_search.mode = HostedWebSearchMode::Cached;
        }
    }

    /**
     * Map a canonical inference request to the OpenAI Responses request body.
     * Public so offline eval harnesses can snapshot exact provider payloads
     * (for example explicit vs provider-native tool-search request bodies).
     */
    pub fn map_request(request: &AgentInferenceRequest) -> Value {
        map_request_with_options(request, RequestMappingOptions::default()).0
    }

    fn schedule_model_refresh(&self) {
        if self
            .refresh_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let provider_id = self.provider_id.clone();
        let base_url = self.base_url.clone();
        let api_key = self.api_key.clone();
        let refresh_in_flight = Arc::clone(&self.refresh_in_flight);
        tokio::spawn(async move {
            let result =
                discover_models_for_provider(&provider_id, &base_url, api_key.as_deref()).await;
            if let Ok(models) = result {
                let _ = save_cached_models(&provider_id, &base_url, &models);
            }
            refresh_in_flight.store(false, Ordering::Release);
        });
    }
}

fn static_dialect_arc(provider_id: &str) -> Arc<dyn ResponsesDialect> {
    match dialect_for_provider(provider_id).name() {
        "xai" => Arc::new(crate::dialect::XaiDialect),
        "openrouter" => Arc::new(OpenRouterDialect),
        "fireworks" => Arc::new(FireworksDialect),
        _ => Arc::new(OpenAiDialect),
    }
}

#[async_trait::async_trait]
impl InferenceEngine for OpenAiResponsesEngine {
    fn id(&self) -> InferenceEngineId {
        self.provider_id.clone()
    }

    fn tool_result_image_input(&self, model: &str) -> bool {
        self.dialect.supports_images(&self.provider_id, model)
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            streaming: true,
            tool_calls: true,
            parallel_tool_calls: true,
            reasoning_summaries: true,
            structured_output: true,
            image_input: true,
            prompt_cache: true,
            provider_metadata: true,
            tool_search: true,
        }
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        self.dialect
            .metadata(&self.display_name, self.api_key.is_some())
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        let cached = cached_models(&self.provider_id, &self.base_url).ok();
        if self.discover_models {
            let should_refresh = force_refresh_requested()
                || cached
                    .as_ref()
                    .map(|entry| entry.is_stale(cache_ttl()))
                    .unwrap_or(true);
            if should_refresh {
                self.schedule_model_refresh();
            }
        }
        let mut models = match cached {
            Some(entry) if !entry.models.is_empty() => entry.models,
            _ => models_for_provider(&self.provider_id, false),
        };
        if let Some(window) = self.context_window {
            for model in &mut models {
                model.context_window = Some(window);
            }
        }
        Ok(models)
    }

    fn requires_native_compaction(&self) -> bool {
        self.provider_id == PROVIDER_OPENAI || self.provider_id == PROVIDER_CODEX
    }

    async fn compact_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<Option<InferenceEventStream>> {
        validate_computer_request(&request, self.dialect.as_ref())?;
        native_compaction::compact(self, ctx, request).await
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        mut request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.apply_provider_capabilities(&mut request);
        validate_computer_request(&request, self.dialect.as_ref())?;
        let Some(api_key) = self.api_key.as_ref() else {
            match self.dialect.api_key_env(&self.provider_id) {
                Some(env_var) => anyhow::bail!(
                    "{} API key is missing; set {env_var} or configure it from the provider menu",
                    self.display_name
                ),
                None => anyhow::bail!(
                    "{} API key is missing; configure it from the provider menu or user config",
                    self.display_name
                ),
            }
        };
        let (mut body, tool_name_map) = map_request_with_options(
            &request,
            RequestMappingOptions {
                dialect: self.dialect.as_ref(),
                thread_id: Some(ctx.thread_id),
            },
        );
        let is_codex = self.provider_id == PROVIDER_CODEX || is_codex_backend_url(&self.base_url);
        if self
            .dialect
            .strips_context_management_on_stream(&self.provider_id)
        {
            body.as_object_mut().unwrap().remove("context_management");
        }
        normalize_stream_turn_body(is_codex, &request, &mut body);
        self.apply_service_tier(&mut body);
        if let Some(routing) = &self.openrouter_routing {
            routing.apply(&mut body);
        }
        let mut request_headers = self.headers.clone();
        if is_codex
            && !ctx.thread_id.is_empty()
            && !request_headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("session_id"))
        {
            request_headers.push(("session_id".to_string(), ctx.thread_id.to_string()));
        }
        let conv_header = self
            .dialect
            .conversation_id_header(ctx.thread_id)
            .map(|(k, v)| (k.to_string(), v.to_string()));
        let continuation =
            openai_provider_native_tool_search(&request).then(|| ClientToolSearchContext {
                base_url: self.base_url.clone(),
                api_key: api_key.clone(),
                headers: request_headers.clone(),
                extra_header: conv_header.clone(),
                body: body.clone(),
                policy: request.runtime.reliability.clone(),
                definitions: client_search_definitions(&body, &tool_name_map),
                catalog: roder_api::tool_search_catalog::ToolSearchCatalog::build(
                    &request
                        .tools
                        .iter()
                        .filter(|tool| tool.name != roder_api::computer::COMPUTER_TOOL_NAME)
                        .cloned()
                        .collect::<Vec<_>>(),
                    &request.runtime.tool_search,
                ),
            });
        // Auto-compaction uses the HTTP context_management contract as well.
        if self.dialect.supports_websocket()
            && body.get("context_management").is_none()
            && websocket_requested(&self.base_url)
            && let Some(stream) = try_websocket_stream(
                WebsocketTarget {
                    base_url: &self.base_url,
                    token: api_key,
                    headers: &request_headers,
                    thread_id: ctx.thread_id,
                    turn_id: ctx.turn_id,
                },
                &body,
                tool_name_map.clone(),
                continuation.clone(),
            )
            .await?
        {
            return Ok(stream);
        }
        let turn_state_key = (is_codex && !ctx.thread_id.is_empty()).then(|| {
            codex_turn_state_key(&self.base_url, &request_headers, api_key, ctx.thread_id)
        });
        let response = send_responses_request_with_codex_state(
            &self.base_url,
            api_key,
            &request_headers,
            conv_header.as_ref().map(|(k, v)| (k.as_str(), v.as_str())),
            &body,
            request.runtime.reliability.as_ref(),
            is_codex,
            turn_state_key.as_deref(),
        )
        .await
        .map_err(|err| self.dialect.contextualize_transport_error(err))?;
        Ok(stream_responses_sse_with_options(
            response.response,
            tool_name_map,
            response.retry_events,
            response.idle_timeout,
            response.enforce_stream_idle_timeout,
            continuation,
        ))
    }
}

pub(crate) fn is_gpt6_2_or_newer(model: &str) -> bool {
    let model = model.strip_prefix("openai/").unwrap_or(model);
    if let Some(rest) = model.strip_prefix("gpt-6.") {
        let minor_digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        return minor_digits.parse::<u32>().is_ok_and(|minor| minor >= 2);
    }
    model
        .strip_prefix("gpt-")
        .and_then(|rest| {
            let major_digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            major_digits.parse::<u32>().ok()
        })
        .is_some_and(|major| major >= 7)
}

pub(crate) fn normalize_stream_turn_body(
    is_codex: bool,
    request: &AgentInferenceRequest,
    body: &mut Value,
) {
    if is_codex || is_gpt6_2_or_newer(&request.model.model) {
        move_instructions_to_leading_developer(body);
    }
    if is_codex {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("max_output_tokens");
            obj.remove("temperature");
            obj.remove("top_p");
            obj.remove("prompt_cache_retention");
        }
        match body.get_mut("text").and_then(Value::as_object_mut) {
            Some(text) => {
                text.entry("verbosity".to_string())
                    .or_insert_with(|| json!("low"));
            }
            None => {
                body["text"] = json!({ "verbosity": "low" });
            }
        }
    }
}

fn move_instructions_to_leading_developer(body: &mut Value) {
    let Some(obj) = body.as_object_mut() else {
        return;
    };
    let Some(instructions) = obj
        .remove("instructions")
        .and_then(|value| value.as_str().map(str::to_string))
        .filter(|text| !text.trim().is_empty())
    else {
        return;
    };
    let dev_item = json!({
        "type": "message",
        "role": "developer",
        "content": [{ "type": "input_text", "text": instructions }]
    });
    match obj.get_mut("input").and_then(Value::as_array_mut) {
        Some(input) => input.insert(0, dev_item),
        None => {
            obj.insert("input".into(), Value::Array(vec![dev_item]));
        }
    }
}
