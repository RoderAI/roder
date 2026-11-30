use roder_api::inference::AgentInferenceRequest;
use roder_api::tool_schema::ToolNameMapper;
use roder_api::tools::ToolChoice;
use serde_json::{Value, json};

pub fn chat_tools(request: &AgentInferenceRequest) -> (Vec<Value>, ToolNameMapper) {
    let mut tools = Vec::with_capacity(request.tools.len());
    let mut tool_name_map = ToolNameMapper::new();
    for tool in &request.tools {
        let tool = tool.normalized_for_model(roder_api::ToolSchemaPolicy::warning());
        let api_name = tool_name_map.sanitize_and_register(&tool.name);
        tools.push(json!({
            "type": "function",
            "function": {
                "name": api_name,
                "description": tool.description,
                "parameters": tool.parameters,
            },
        }));
    }
    (tools, tool_name_map)
}

pub fn chat_tool_choice(choice: &ToolChoice, tool_name_map: &ToolNameMapper) -> Value {
    match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::Any => json!("required"),
        ToolChoice::None => json!("none"),
        ToolChoice::Specific(name) => json!({
            "type": "function",
            "function": { "name": tool_name_map.api_name(name) },
        }),
    }
}
