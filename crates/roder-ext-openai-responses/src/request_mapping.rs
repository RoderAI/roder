//! Canonical-to-Responses JSON request mapping and tool-name sanitization.

use roder_api::inference::AgentInferenceRequest;
use roder_api::tool_schema::{ToolNameMapper, sanitize_tool_name};
use serde_json::{Value, json};

use crate::dialect::{OpenAiDialect, ResponsesDialect};
use crate::instructions::{response_input_items_with_options, stable_responses_instructions};
use crate::tool_definitions::responses_tools;

#[derive(Debug, Clone, Copy)]
pub struct RequestMappingOptions<'a> {
    pub dialect: &'a dyn ResponsesDialect,
    pub thread_id: Option<&'a str>,
}

impl Default for RequestMappingOptions<'_> {
    fn default() -> Self {
        Self {
            dialect: &OpenAiDialect,
            thread_id: None,
        }
    }
}

pub(crate) fn replay_api_name(mapper: &ToolNameMapper, tool_name: &str) -> String {
    let mapped = mapper.api_name(tool_name);
    if mapped != tool_name {
        return mapped.to_string();
    }
    let sanitized = sanitize_tool_name(tool_name);
    if sanitized.is_empty() {
        "tool".to_string()
    } else {
        sanitized
    }
}

pub(crate) fn persistent_enabled(
    request: &AgentInferenceRequest,
    dialect: &dyn ResponsesDialect,
) -> bool {
    request.reasoning.enabled
        && request.reasoning.level.as_deref() == Some(roder_api::REASONING_PERSISTENT)
        && dialect.name() == OpenAiDialect.name()
        && matches!(
            request.model.provider.as_str(),
            roder_api::PROVIDER_OPENAI | roder_api::PROVIDER_CODEX
        )
        && roder_api::model_supports_reasoning_effort(
            &request.model.model_ref(),
            roder_api::REASONING_PERSISTENT,
        )
}

pub(crate) fn map_request_with_options(
    request: &AgentInferenceRequest,
    options: RequestMappingOptions<'_>,
) -> (Value, ToolNameMapper) {
    let dialect = options.dialect;
    let (mut tools, tool_name_map) = responses_tools(request, dialect);
    let supports_images = dialect.supports_images(&request.model.provider, &request.model.model);
    let input =
        response_input_items_with_options(request, &tool_name_map, dialect, supports_images);
    let mut body = json!({
        "model": request.model.model,
        "input": input,
        "store": false,
        "stream": true,
    });
    if dialect.uses_top_level_instructions()
        && let Some(instructions) = stable_responses_instructions(request)
    {
        body["instructions"] = json!(instructions);
    }
    if let Some(max_tokens) = request.output.max_tokens {
        body["max_output_tokens"] = json!(max_tokens);
    }
    if let Some(temperature) = request.output.temperature {
        body["temperature"] = json!(temperature);
    }
    if let Some(top_p) = request.output.top_p {
        body["top_p"] = json!(top_p);
    }
    if let Some(format) = request.output.response_format.as_ref() {
        body["text"] = json!({ "format": format });
    }
    if let Some(verbosity) = request.runtime.verbosity.as_ref()
        && dialect.supports_text_verbosity()
    {
        body["text"]["verbosity"] = json!(verbosity);
    }
    // Persistent is a picker mode, not a literal wire effort.
    let persistent = persistent_enabled(request, dialect);
    let clock = persistent && request.model.provider == roder_api::PROVIDER_OPENAI;
    if clock {
        body["reasoning"] = json!({"experimental":{"persistent":{"deadline":"24h"}}});
        tools.push(json!({"type":"clock"}));
    } else if persistent {
        // Codex uses client-owned timing and calls this effort "disabled".
        body["reasoning"] = json!({"effort":"disabled","summary":"auto"});
    } else if request.reasoning.enabled
        && request.reasoning.level.as_deref() != Some(roder_api::REASONING_PERSISTENT)
    {
        dialect.apply_reasoning(request, &mut body);
    } else if !request.reasoning.enabled {
        dialect.apply_reasoning_off(request, &mut body);
    }
    dialect.apply_response_includes(request, &mut body);
    if !persistent
        && dialect.supports_request_service_tier()
        && let Some(service_tier) = request
            .runtime
            .service_tier
            .as_deref()
            .filter(|tier| !tier.is_empty())
    {
        body["service_tier"] = json!(service_tier);
    }
    if !tools.is_empty() {
        body["tools"] = json!(tools);
        body["tool_choice"] = match &request.tool_choice {
            roder_api::tools::ToolChoice::None
                if request.tools.is_empty()
                    && (clock || request.runtime.hosted_web_search.is_enabled()) =>
            {
                json!("auto")
            }
            roder_api::tools::ToolChoice::None => json!("none"),
            roder_api::tools::ToolChoice::Specific(name) => {
                if name == roder_api::computer::COMPUTER_TOOL_NAME {
                    json!({"type":"computer"})
                } else {
                    let name = tool_name_map.api_name(name);
                    json!({ "type": "function", "name": name })
                }
            }
            roder_api::tools::ToolChoice::Auto => json!("auto"),
            roder_api::tools::ToolChoice::Any => json!("required"),
        };
        if !request.tools.is_empty() {
            body["parallel_tool_calls"] = json!(
                !request
                    .tools
                    .iter()
                    .any(|tool| tool.name == roder_api::computer::COMPUTER_TOOL_NAME)
                    && request.runtime.parallel_tool_calls.unwrap_or(true)
            );
        }
    }
    dialect.apply_prompt_cache(request, options.thread_id, &mut body);
    if dialect.supports_context_management()
        && let Some(threshold) = request
            .runtime
            .auto_compact_token_limit
            .filter(|threshold| *threshold > 0)
    {
        body["context_management"] =
            json!([{ "type": "compaction", "compact_threshold": threshold }]);
    }
    (body, tool_name_map)
}
