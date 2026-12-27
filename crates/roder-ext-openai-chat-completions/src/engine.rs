use futures::StreamExt;
use roder_api::catalog::{PROVIDER_OPENAI, models_for_provider};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEvent,
    InferenceEventStream, InferenceProviderContext, InferenceProviderMetadata,
    InferenceTurnContext, ModelDescriptor, ProviderAuthType,
};
use roder_api::tool_schema::ToolNameMapper;
use roder_http_kit::{HttpRequestOptions, post_sse, shared_http_client};
use serde_json::{Value, json};

use crate::dialect::{
    ChatCompletionsDialect, ChatCompletionsRequestConfig, ChatThinkingMode, MaxTokensField,
};
use crate::messages::chat_messages;
use crate::stream::{ChatStreamState, estimate_prompt_tokens};
use crate::tools::{chat_tool_choice, chat_tools};

const OPENAI_DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

/// Generic OpenAI-compatible Chat Completions [`InferenceEngine`] parameterized
/// by a [`ChatCompletionsDialect`].
pub struct ChatCompletionsEngine<D: ChatCompletionsDialect> {
    dialect: D,
}

impl<D: ChatCompletionsDialect> ChatCompletionsEngine<D> {
    pub fn new(dialect: D) -> Self {
        Self { dialect }
    }

    pub fn dialect(&self) -> &D {
        &self.dialect
    }
}

#[async_trait::async_trait]
impl<D: ChatCompletionsDialect> InferenceEngine for ChatCompletionsEngine<D> {
    fn id(&self) -> InferenceEngineId {
        self.dialect.id()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        self.dialect.capabilities()
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        self.dialect.metadata()
    }

    async fn list_models(
        &self,
        ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        self.dialect.list_models(ctx).await
    }

    fn tool_result_image_input(&self, model: &str) -> bool {
        self.dialect.tool_result_image_input(model)
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let config = self.dialect.resolve_request_config(ctx, &request).await?;
        stream_chat_completions_with_customizer(config, request, |req, body| {
            self.dialect.customize_request_body(req, body);
        })
        .await
    }
}

/// Built-in dialect for OpenAI's own Chat Completions endpoint.
pub struct OpenAiChatDialect {
    api_key: String,
    base_url: String,
}

impl OpenAiChatDialect {
    pub fn new(api_key: String) -> Self {
        let base_url = crate::dialect::env_nonempty("OPENAI_BASE_URL")
            .unwrap_or_else(|| OPENAI_DEFAULT_BASE_URL.to_string());
        Self { api_key, base_url }
    }
}

#[async_trait::async_trait]
impl ChatCompletionsDialect for OpenAiChatDialect {
    fn id(&self) -> InferenceEngineId {
        "openai-chat-completions".to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            streaming: true,
            tool_calls: true,
            parallel_tool_calls: true,
            reasoning_summaries: false,
            structured_output: true,
            image_input: true,
            prompt_cache: false,
            provider_metadata: true,
            tool_search: false,
        }
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "OpenAI Chat Completions".to_string(),
            description: Some("OpenAI Chat Completions streaming provider".to_string()),
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("OPENAI_API_KEY".to_string()),
            auth_configured: Some(!self.api_key.trim().is_empty()),
            recommended: false,
            sort_order: 30,
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(models_for_provider(PROVIDER_OPENAI, false))
    }

    async fn resolve_request_config(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: &AgentInferenceRequest,
    ) -> anyhow::Result<ChatCompletionsRequestConfig> {
        Ok(ChatCompletionsRequestConfig::bearer(
            "OpenAI Chat Completions",
            self.base_url.clone(),
            self.api_key.clone(),
        ))
    }
}

/// OpenAI Chat Completions engine backed by the unified streaming
/// [`ChatCompletionsEngine`].
pub struct OpenAiChatCompletionsEngine {
    inner: ChatCompletionsEngine<OpenAiChatDialect>,
}

impl OpenAiChatCompletionsEngine {
    pub fn new(api_key: String) -> Self {
        Self {
            inner: ChatCompletionsEngine::new(OpenAiChatDialect::new(api_key)),
        }
    }

    pub fn build_request_body(&self, req: &AgentInferenceRequest) -> Value {
        let config = ChatCompletionsRequestConfig::bearer(
            "OpenAI Chat Completions",
            OPENAI_DEFAULT_BASE_URL,
            "",
        );
        build_chat_request_body(&config, req).0
    }
}

#[async_trait::async_trait]
impl InferenceEngine for OpenAiChatCompletionsEngine {
    fn id(&self) -> InferenceEngineId {
        self.inner.id()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        self.inner.capabilities()
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        self.inner.metadata()
    }

    async fn list_models(
        &self,
        ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        self.inner.list_models(ctx).await
    }

    fn tool_result_image_input(&self, model: &str) -> bool {
        self.inner.tool_result_image_input(model)
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.inner.stream_turn(ctx, request).await
    }
}

pub fn build_chat_request_body(
    config: &ChatCompletionsRequestConfig,
    request: &AgentInferenceRequest,
) -> (Value, ToolNameMapper, u32) {
    let (tools, tool_name_map) = chat_tools(request);
    let estimated_prompt_tokens = if config.stream_options.fallback_usage_estimate {
        estimate_prompt_tokens(request, &tools)
    } else {
        0
    };
    let mut body = json!({
        "model": request.model.model,
        "messages": chat_messages(request, &tool_name_map),
        "stream": true,
    });
    if config.include_stream_usage {
        body["stream_options"] = json!({ "include_usage": true });
    }
    apply_thinking_mode(config.thinking_mode, request, &mut body);
    if !tools.is_empty() {
        body["tools"] = json!(tools);
        body["tool_choice"] = chat_tool_choice(&request.tool_choice, &tool_name_map);
        if config.include_parallel_tool_calls {
            body["parallel_tool_calls"] =
                json!(request.runtime.parallel_tool_calls.unwrap_or(true));
        }
    }
    if let Some(max_tokens) = request.output.max_tokens {
        match config.max_tokens_field {
            MaxTokensField::MaxTokens => body["max_tokens"] = json!(max_tokens),
            MaxTokensField::MaxCompletionTokens => {
                body["max_completion_tokens"] = json!(max_tokens)
            }
        }
    }
    if let Some(temperature) = request.output.temperature {
        body["temperature"] = json!(temperature);
    }
    if let Some(top_p) = request.output.top_p {
        body["top_p"] = json!(top_p);
    }
    if let Some(response_format) = &request.output.response_format {
        body["response_format"] = response_format.clone();
    }
    (body, tool_name_map, estimated_prompt_tokens)
}

fn apply_thinking_mode(mode: ChatThinkingMode, request: &AgentInferenceRequest, body: &mut Value) {
    match mode {
        ChatThinkingMode::AlwaysDisabled => {
            body["thinking"] = json!({ "type": "disabled" });
        }
        ChatThinkingMode::DeepSeekToggle => {
            if request.reasoning.enabled {
                body["thinking"] = json!({ "type": "enabled" });
                if let Some(level) = request.reasoning.level.as_deref() {
                    body["reasoning_effort"] = json!(map_deepseek_thinking_effort(level));
                }
                fill_missing_tool_call_reasoning(body);
            } else {
                body["thinking"] = json!({ "type": "disabled" });
            }
        }
        ChatThinkingMode::Standard => {
            if request.reasoning.enabled
                && let Some(level) = request.reasoning.level.as_deref()
            {
                body["reasoning_effort"] = json!(level);
            }
        }
    }
}

/// With thinking on, DeepSeek rejects a tool call in the current turn that has
/// no `reasoning_content`. The model sometimes calls a tool without thinking,
/// and a call may come from another model. An empty string is accepted.
fn fill_missing_tool_call_reasoning(body: &mut Value) {
    let messages = body["messages"].as_array_mut().into_iter().flatten();
    for message in messages.filter_map(Value::as_object_mut) {
        if message.contains_key("tool_calls") {
            message.entry("reasoning_content").or_insert(json!(""));
        }
    }
}

fn map_deepseek_thinking_effort(level: &str) -> &str {
    match level {
        "minimal" => "low",
        "medium" => "high",
        "ultra" => "max",
        other => other,
    }
}

pub async fn stream_chat_completions(
    config: ChatCompletionsRequestConfig,
    request: AgentInferenceRequest,
) -> anyhow::Result<InferenceEventStream> {
    stream_chat_completions_with_customizer(config, request, |_, _| {}).await
}

async fn stream_chat_completions_with_customizer(
    config: ChatCompletionsRequestConfig,
    request: AgentInferenceRequest,
    customize: impl FnOnce(&AgentInferenceRequest, &mut Value),
) -> anyhow::Result<InferenceEventStream> {
    let (mut body, tool_name_map, estimated_prompt_tokens) =
        build_chat_request_body(&config, &request);
    customize(&request, &mut body);

    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let headers = resolved_request_headers(&config, &request);
    let options = HttpRequestOptions::new(&config.provider_name, "Chat Completions")
        .with_auth(&config.auth)
        .with_headers(&headers)
        .with_policy(request.runtime.reliability.as_ref());
    let sse = post_sse(shared_http_client(), &url, &body, &options).await?;

    let stream_options = config.stream_options;
    let mut frames = sse.stream;
    let retry_events = sse.retry_events;
    let stream = async_stream::try_stream! {
        for retry in retry_events {
            yield InferenceEvent::ProviderMetadata(retry);
        }
        let mut state = ChatStreamState::with_options(
            tool_name_map,
            stream_options,
            estimated_prompt_tokens,
        );
        while let Some(frame) = frames.next().await {
            let frame = frame?;
            for event in state.push_sse_frame(&frame)? {
                yield event;
            }
        }
        for event in state.finish() {
            yield event;
        }
    };

    Ok(Box::pin(stream))
}

fn openrouter_session_id(key: &str) -> &str {
    match key.char_indices().nth(256) {
        Some((end, _)) => &key[..end],
        None => key,
    }
}

fn is_openrouter_endpoint(config: &ChatCompletionsRequestConfig) -> bool {
    if config.provider_name.eq_ignore_ascii_case("openrouter") {
        return true;
    }
    reqwest::Url::parse(&config.base_url)
        .ok()
        .and_then(|url| {
            url.host_str()
                .map(|host| host.eq_ignore_ascii_case("openrouter.ai"))
        })
        .unwrap_or(false)
}

fn resolved_request_headers(
    config: &ChatCompletionsRequestConfig,
    request: &AgentInferenceRequest,
) -> Vec<(String, String)> {
    let mut headers = config.headers.clone();
    let header_name = config
        .session_id_header
        .or_else(|| is_openrouter_endpoint(config).then_some("x-session-id"));
    if let Some(name) = header_name
        && !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
    {
        let raw_key = request
            .runtime
            .prompt_cache_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                request
                    .runtime
                    .trace_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            });
        if let Some(key) = raw_key {
            let value = if name.eq_ignore_ascii_case("x-session-id") {
                openrouter_session_id(key)
            } else {
                key
            };
            headers.push((name.to_string(), value.to_string()));
        }
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::inference::{InstructionBundle, ModelSelection};
    use roder_api::tools::ToolChoice;

    #[test]
    fn openrouter_endpoint_detection_requires_exact_host_or_provider_name() {
        let mut req = AgentInferenceRequest {
            model: ModelSelection::roder("custom", "deepseek/deepseek-v4.1-flash"),
            instructions: InstructionBundle::default(),
            transcript: Vec::new(),
            tools: Vec::new(),
            tool_choice: ToolChoice::Auto,
            reasoning: Default::default(),
            output: Default::default(),
            runtime: Default::default(),
            metadata: json!({}),
        };
        req.runtime.trace_id = Some("sess-1".into());

        let exact =
            ChatCompletionsRequestConfig::bearer("Custom", "https://openrouter.ai/api/v1", "k");
        assert!(
            resolved_request_headers(&exact, &req)
                .iter()
                .any(|(k, v)| k == "x-session-id" && v == "sess-1")
        );

        for spoofed in [
            "https://proxy.example.test/openrouter.ai/v1",
            "https://openrouter.ai.example.test/v1",
        ] {
            let cfg = ChatCompletionsRequestConfig::bearer("Custom", spoofed, "k");
            assert!(
                !resolved_request_headers(&cfg, &req)
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case("x-session-id")),
                "must not send x-session-id to {spoofed}"
            );
        }
    }
}
