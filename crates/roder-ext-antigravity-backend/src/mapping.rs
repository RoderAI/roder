use roder_api::backend::{BackendEvent, BackendModel};
use roder_api::inference::TokenUsage;
use serde_json::Value;

pub(crate) fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(text).collect::<Vec<_>>().join("\n"),
        Value::Object(_) => {
            if let Some(content) = value.get("content") {
                text(content)
            } else {
                value["text"].as_str().unwrap_or("").to_owned()
            }
        }
        _ => String::new(),
    }
}

pub(crate) fn choices(option: &Value) -> Vec<&Value> {
    option["options"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|entry| {
            entry["options"]
                .as_array()
                .map(|group| group.iter().collect())
                .unwrap_or_else(|| vec![entry])
        })
        .collect()
}

pub(crate) fn config<'a>(state: &'a Value, category: &str) -> Option<&'a Value> {
    state["configOptions"].as_array()?.iter().find(|option| {
        option["id"].as_str() == Some(category) || option["category"].as_str() == Some(category)
    })
}

pub(crate) fn infer_provider(entry: &Value, id: &str) -> String {
    for key in ["provider", "modelProvider", "vendor"] {
        if let Some(provider) = entry
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return roder_api::catalog::normalize_provider_id(provider);
        }
    }
    infer_provider_from_id(id).to_owned()
}

pub(crate) fn infer_provider_from_id(id: &str) -> &'static str {
    let lower = id.trim().to_ascii_lowercase();
    if lower.starts_with("claude-") || lower.starts_with("claude_") || lower == "claude" {
        "anthropic"
    } else if lower.starts_with("gpt-") || lower.starts_with("gpt_") {
        "openai"
    } else {
        "google"
    }
}

pub(crate) fn normalize_model_id(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if let Ok(model_ref) = roder_api::ModelRef::parse(trimmed)
        && roder_api::is_built_in_backend(&model_ref.backend)
    {
        anyhow::ensure!(
            model_ref.backend == roder_api::BACKEND_ANTIGRAVITY,
            "Antigravity backend cannot run model for backend {:?}",
            model_ref.backend
        );
        return Ok(model_ref.model_id);
    }
    if let Some((provider, id)) = trimmed.split_once('/')
        && !provider.trim().is_empty()
        && !id.trim().is_empty()
    {
        return Ok(id.trim().to_owned());
    }
    Ok(trimmed.to_owned())
}

/// Ordering for thinking levels agy encodes in legacy `<model>-<level>` ids.
const EFFORT_ORDER: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

fn effort_rank(effort: &str) -> usize {
    EFFORT_ORDER
        .iter()
        .position(|known| *known == effort)
        .unwrap_or(EFFORT_ORDER.len())
}

/// The `thought_level` config option only describes the current model, but
/// agy's legacy `availableModels` list carries one `<model>-<level>` entry per
/// thinking level for every model, so use it for the other models.
fn variant_efforts(state: &Value, id: &str, advertised: &[String]) -> Vec<String> {
    let prefix = format!("{id}-");
    let mut efforts = state["models"]["availableModels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["modelId"].as_str()?.strip_prefix(prefix.as_str()))
        .filter(|effort| {
            EFFORT_ORDER.contains(effort) || advertised.iter().any(|known| known == effort)
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    efforts.sort_by_key(|effort| effort_rank(effort));
    efforts.dedup();
    efforts
}

pub(crate) fn models(state: &Value) -> Vec<BackendModel> {
    let thinking = config(state, "thought_level");
    let default_reasoning = thinking
        .and_then(|option| option["currentValue"].as_str())
        .unwrap_or("");
    let reasoning_efforts = thinking
        .map(choices)
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry["value"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    if let Some(option) = config(state, "model") {
        return choices(option)
            .into_iter()
            .filter_map(|entry| {
                let id = entry["value"].as_str()?;
                let current = option["currentValue"].as_str() == Some(id);
                let (default_reasoning, reasoning_efforts) = if current {
                    (default_reasoning.to_owned(), reasoning_efforts.clone())
                } else {
                    let efforts = variant_efforts(state, id, &reasoning_efforts);
                    let default = if efforts.iter().any(|effort| effort == "medium") {
                        "medium".to_owned()
                    } else {
                        efforts.first().cloned().unwrap_or_default()
                    };
                    (default, efforts)
                };
                Some(BackendModel {
                    provider: infer_provider(entry, id),
                    id: id.into(),
                    context_window: None,
                    name: entry["name"].as_str().unwrap_or(id).into(),
                    is_default: current,
                    default_reasoning,
                    reasoning_efforts,
                })
            })
            .collect();
    }
    state["models"]["availableModels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry["modelId"].as_str()?;
            Some(BackendModel {
                provider: infer_provider(entry, id),
                id: id.into(),
                context_window: None,
                name: entry["name"].as_str().unwrap_or(id).into(),
                is_default: state["models"]["currentModelId"].as_str() == Some(id),
                default_reasoning: if state["models"]["currentModelId"].as_str() == Some(id) {
                    default_reasoning.into()
                } else {
                    String::new()
                },
                reasoning_efforts: if state["models"]["currentModelId"].as_str() == Some(id) {
                    reasoning_efforts.clone()
                } else {
                    Vec::new()
                },
            })
        })
        .collect()
}

pub(crate) fn usage(value: &Value) -> Option<TokenUsage> {
    let value = value.get("usage").unwrap_or(value);
    let read = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| value[*name].as_u64())
            .map(|n| n.min(u32::MAX as u64) as u32)
    };
    let cached = read(&["cachedReadTokens", "cachedContentTokenCount"]).unwrap_or_default();
    let input = read(&["inputTokens"])
        .map(|n| n.saturating_add(cached))
        .or_else(|| read(&["promptTokens", "input_tokens"]));
    let output = read(&["outputTokens", "completionTokens", "output_tokens"]);
    let total = read(&["totalTokens", "total_tokens"]);
    if input.is_none() && output.is_none() && total.is_none() {
        return None;
    }
    Some(
        TokenUsage::new(
            input.unwrap_or_default(),
            output.unwrap_or_default(),
            total.unwrap_or_else(|| {
                input
                    .unwrap_or_default()
                    .saturating_add(output.unwrap_or_default())
            }),
        )
        .with_cached_prompt_tokens(cached),
    )
}

pub(crate) fn raw_output_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(items) if items.is_empty() => String::new(),
        Value::Object(map) => {
            if let Some(output) = map.get("output").and_then(Value::as_str) {
                output.to_owned()
            } else if map.is_empty() {
                String::new()
            } else {
                serde_json::to_string(value).unwrap_or_default()
            }
        }
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

pub(crate) fn tool_label(update: &Value) -> Option<&str> {
    update["title"]
        .as_str()
        .filter(|value| !value.is_empty())
        .or_else(|| update["name"].as_str().filter(|value| !value.is_empty()))
}

pub(crate) fn tool_input(update: &Value) -> Option<Value> {
    update
        .get("rawInput")
        .or_else(|| update.get("args"))
        .cloned()
}

pub(crate) fn tool_output(update: &Value) -> Option<String> {
    update
        .get("content")
        .map(text)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            update
                .get("rawOutput")
                .map(raw_output_text)
                .filter(|value| !value.is_empty())
        })
}

pub(crate) fn update_events(update: &Value) -> Vec<BackendEvent> {
    let mut events = Vec::new();
    match update["sessionUpdate"].as_str().unwrap_or("") {
        "agent_message_chunk" => events.push(BackendEvent::Text(text(&update["content"]))),
        "tool_call" | "tool_call_update" => {
            let id = update["toolCallId"].as_str().unwrap_or("").to_owned();
            let label = tool_label(update).unwrap_or("Antigravity tool").to_owned();
            let input = tool_input(update);
            let output = tool_output(update).unwrap_or_default();
            let status = update["status"].as_str().unwrap_or("pending");
            if update["sessionUpdate"] == "tool_call" {
                events.push(BackendEvent::ToolStarted {
                    id: id.clone(),
                    label: label.clone(),
                    input,
                });
            }
            if !output.is_empty() {
                events.push(BackendEvent::ToolOutput {
                    id: id.clone(),
                    text: output.clone(),
                });
            }
            if matches!(status, "completed" | "failed") {
                events.push(BackendEvent::ToolFinished {
                    id,
                    label,
                    summary: output,
                    is_error: status == "failed",
                });
            }
            for location in update["locations"].as_array().into_iter().flatten() {
                if matches!(update["kind"].as_str(), Some("edit" | "delete" | "move"))
                    && update["status"] == "completed"
                    && let Some(path) = location["path"].as_str()
                {
                    events.push(BackendEvent::FileChanged {
                        path: path.into(),
                        change_type: update["kind"].as_str().unwrap_or("edit").into(),
                    });
                }
            }
        }
        "usage_update" => {
            if let Some(usage) = usage(update) {
                events.push(BackendEvent::Usage(usage));
            }
            events.push(BackendEvent::ProviderMetadata(update.clone()));
        }
        "agent_thought_chunk" | "plan" => {
            events.push(BackendEvent::ProviderMetadata(update.clone()));
        }
        _ => {}
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn completed_tool_call_emits_start_before_finish_with_args_and_raw_output_fallbacks() {
        let events = update_events(&json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-1",
            "name": "invoke_subagent",
            "status": "completed",
            "args": {"prompt": "check"},
            "rawOutput": {"output": "subagent done"}
        }));
        assert!(matches!(
            &events[..],
            [
                BackendEvent::ToolStarted { id, label, input: Some(input) },
                BackendEvent::ToolOutput { id: out_id, text },
                BackendEvent::ToolFinished { id: fin_id, label: fin_label, summary, is_error: false }
            ] if id == "call-1"
                && label == "invoke_subagent"
                && input == &json!({"prompt": "check"})
                && out_id == "call-1"
                && text == "subagent done"
                && fin_id == "call-1"
                && fin_label == "invoke_subagent"
                && summary == "subagent done"
        ));
    }

    #[test]
    fn raw_output_falls_back_to_string_or_non_empty_json() {
        assert_eq!(raw_output_text(&json!("plain")), "plain");
        assert_eq!(raw_output_text(&json!({"output": "wrapped"})), "wrapped");
        assert_eq!(raw_output_text(&json!({"ok": true})), r#"{"ok":true}"#);
        assert_eq!(raw_output_text(&json!({})), "");
        assert_eq!(raw_output_text(&json!([])), "");
        assert_eq!(raw_output_text(&Value::Null), "");
    }

    #[test]
    fn infers_antigravity_upstream_providers_from_metadata_or_id() {
        assert_eq!(infer_provider(&json!({}), "claude-sonnet-4-5"), "anthropic");
        assert_eq!(infer_provider(&json!({}), "gpt-5.4"), "openai");
        assert_eq!(infer_provider(&json!({}), "gemini-2.5-pro"), "google");
        assert_eq!(
            infer_provider(&json!({"provider": "Anthropic"}), "custom-id"),
            "anthropic"
        );
        assert_eq!(
            infer_provider(&json!({"modelProvider": "openai"}), "custom-id"),
            "openai"
        );
    }

    #[test]
    fn every_model_reports_its_own_thinking_levels() {
        let variants = |base: &str, levels: &[&str]| {
            levels
                .iter()
                .map(|level| json!({"modelId": format!("{base}-{level}")}))
                .collect::<Vec<_>>()
        };
        let mut available = variants("gemini-4-neon", &["high", "xhigh", "medium", "low"]);
        available.extend(variants("gemini-4-carbon", &["medium", "high", "low"]));
        available.push(json!({"modelId": "gemini-pro-orchestrator-neon"}));
        available.push(json!({"modelId": "gemini-pro-orchestrator"}));
        let state = json!({
            "models": {"availableModels": available, "currentModelId": "gemini-4-neon-high"},
            "configOptions": [
                {"id": "model", "currentValue": "gemini-4-neon", "options": [
                    {"value": "gemini-4-neon", "name": "Gemini 4 Neon"},
                    {"value": "gemini-4-carbon", "name": "Gemini 4 Carbon"},
                    {"value": "gemini-pro-orchestrator", "name": "Orchestrator (Carbon)"},
                    {"value": "gemini-pro-orchestrator-neon", "name": "Orchestrator (Neon)"}
                ]},
                {"id": "thought_level", "currentValue": "high", "options": [
                    {"value": "low"}, {"value": "medium"}, {"value": "high"}, {"value": "xhigh"}
                ]}
            ]
        });
        let models = models(&state);
        let summary = models
            .iter()
            .map(|model| {
                (
                    model.id.as_str(),
                    model.default_reasoning.as_str(),
                    model.reasoning_efforts.join(","),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            summary,
            [
                ("gemini-4-neon", "high", "low,medium,high,xhigh".to_owned()),
                ("gemini-4-carbon", "medium", "low,medium,high".to_owned()),
                ("gemini-pro-orchestrator", "", String::new()),
                ("gemini-pro-orchestrator-neon", "", String::new()),
            ]
        );
    }

    #[test]
    fn normalizes_antigravity_model_specs() {
        assert_eq!(
            normalize_model_id("antigravity/anthropic/claude-sonnet-4-5").unwrap(),
            "claude-sonnet-4-5"
        );
        assert_eq!(
            normalize_model_id("agy/google/gemini-2.5-pro").unwrap(),
            "gemini-2.5-pro"
        );
        assert_eq!(
            normalize_model_id("google/gemini-2.5-pro").unwrap(),
            "gemini-2.5-pro"
        );
        assert_eq!(
            normalize_model_id("gemini-2.5-pro").unwrap(),
            "gemini-2.5-pro"
        );
        assert!(normalize_model_id("codex/openai/gpt-5.4").is_err());
    }
}
