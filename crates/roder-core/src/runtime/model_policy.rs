use super::*;

impl Runtime {
    pub(super) async fn persist_model_profile_segment(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        profile: Option<&ModelHarnessProfile>,
        provider: &str,
        model: &str,
        segment: &str,
    ) -> anyhow::Result<()> {
        let item = TranscriptItem::ProviderMetadata(model_profile_segment_metadata(
            profile, provider, model, segment,
        ));
        self.persist_turn_item(thread_id, turn_id, &item).await
    }

    pub(super) fn task_ledger_tool_specs(
        &self,
        profile: Option<&ModelHarnessProfile>,
    ) -> Vec<roder_api::tools::ToolSpec> {
        self.tool_registry
            .get(TASK_LEDGER_TOOL_NAME)
            .map(|tool| {
                tool.spec()
                    .normalized_for_model_profile(schema_policy_for_model(profile))
            })
            .into_iter()
            .collect()
    }
}

pub(super) fn reasoning_for_model(
    cfg: &RuntimeConfig,
    provider: &str,
    model: &str,
) -> ReasoningConfig {
    let level = effective_reasoning_for_model(cfg, provider, model);
    match level.as_str() {
        "" | REASONING_NONE => ReasoningConfig::default(),
        level => ReasoningConfig {
            enabled: true,
            level: Some(level.to_string()),
        },
    }
}

/// Leave output headroom and a margin for tokenizers that differ from our
/// conservative character-based estimate.
pub(crate) fn custom_chat_prompt_limit(context_window: u32) -> u32 {
    custom_chat_prompt_limit_for_output(context_window, 2_048)
}

pub(super) fn custom_chat_prompt_limit_for_output(context_window: u32, max_output: u32) -> u32 {
    context_window.saturating_sub(
        (context_window / 4)
            .max(max_output.saturating_add(512))
            .max(2_048),
    )
}

pub(super) fn custom_chat_request_overhead(request: &AgentInferenceRequest) -> u32 {
    let instruction_bytes = [
        request.instructions.system.as_deref(),
        request.instructions.developer.as_deref(),
        request.instructions.developer_context.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::len)
    .sum::<usize>();
    let tool_bytes = request
        .tools
        .iter()
        .map(|tool| serde_json::to_string(tool).map_or(0, |json| json.len()))
        .sum::<usize>();
    // Chat message wrappers, tool choice and other transport fields.
    u32::try_from(instruction_bytes.saturating_add(tool_bytes).div_ceil(4))
        .unwrap_or(u32::MAX)
        .saturating_add(256)
}

pub(super) fn server_side_compaction_threshold(
    cfg: &RuntimeConfig,
    provider: &str,
    model: &str,
) -> Option<u32> {
    let entry = lookup_provider_model(provider, model)?;
    if !entry.supports_compaction {
        return None;
    }
    if let Some((_, threshold)) = crate::context_window::model_context_budgets(cfg, provider, model)
    {
        return (threshold > 0).then_some(threshold);
    }
    cfg.auto_compact_token_limit
        .or_else(|| {
            model_profile_for_provider_model(cfg, provider, model)
                .and_then(|profile| profile.auto_compact_token_limit)
        })
        .or(Some(entry.auto_compact_token_limit))
        .filter(|threshold| *threshold > 0)
}

pub(crate) fn tool_search_for_provider_model(
    cfg: &RuntimeConfig,
    provider: &str,
    model: &str,
) -> ToolSearchConfig {
    let mut resolved = cfg.tool_search.clone();
    if let Some(provider_config) = cfg.provider_tool_search.get(provider) {
        provider_config.apply_to(&mut resolved);
    }
    let model_ref = ModelRef::roder(provider, model);
    if let Some(model_config) = cfg.model_tool_search.get(&model_ref) {
        model_config.apply_to(&mut resolved);
    }
    resolved
}

pub(super) fn parallel_tool_calls_for_model(
    cfg: &RuntimeConfig,
    provider: &str,
    model: &str,
) -> bool {
    let model_ref = ModelRef::roder(provider, model);
    cfg.model_parallel_tool_calls
        .get(&model_ref)
        .copied()
        .or_else(|| {
            model_profile_for_provider_model(cfg, provider, model)
                .and_then(|profile| profile.parallel_tool_calls)
        })
        .unwrap_or(true)
}

pub(super) fn effective_reasoning_for_model(
    cfg: &RuntimeConfig,
    provider: &str,
    model: &str,
) -> String {
    let base_reasoning = default_effective_reasoning_for_model(cfg, provider, model);
    if cfg.dynamic_workflows.effort_profile == DynamicWorkflowEffortProfile::Ultracode {
        let model_ref = ModelRef::roder(provider, model);
        return ultracode_reasoning_level_for_model(
            &model_ref,
            &cfg.speed_policy.ultracode_reasoning,
            &base_reasoning,
        );
    }
    base_reasoning
}

pub(super) fn default_effective_reasoning_for_model(
    cfg: &RuntimeConfig,
    provider: &str,
    model: &str,
) -> String {
    let Some(entry) = lookup_provider_model(provider, model) else {
        return cfg
            .reasoning
            .clone()
            .unwrap_or_else(|| REASONING_NONE.to_string());
    };
    if entry.supported_reasoning.is_empty() {
        return REASONING_NONE.to_string();
    }
    cfg.reasoning
        .as_deref()
        .filter(|reasoning| {
            entry
                .supported_reasoning
                .iter()
                .any(|option| option.effort == *reasoning)
        })
        .map(str::to_string)
        .or_else(|| {
            model_profile_for_provider_model(cfg, provider, model)
                .and_then(|profile| profile.reasoning.orientation)
                .filter(|reasoning| {
                    entry
                        .supported_reasoning
                        .iter()
                        .any(|option| option.effort == reasoning)
                })
        })
        .unwrap_or_else(|| entry.default_reasoning.to_string())
}

pub(super) fn validate_reasoning_effort(
    provider: &str,
    model: &str,
    effort: &str,
) -> anyhow::Result<()> {
    let model_ref = ModelRef::roder(provider, model);
    if effort == REASONING_NONE && !model_supports_reasoning_effort(&model_ref, effort) {
        return Ok(());
    }
    let Some(entry) = lookup_model_ref(&model_ref) else {
        return Ok(());
    };
    if entry
        .supported_reasoning
        .iter()
        .any(|option| option.effort == effort)
    {
        Ok(())
    } else {
        anyhow::bail!("model {model_ref} does not support reasoning effort {effort}")
    }
}

pub(super) fn validate_runtime_config_reasoning(cfg: &RuntimeConfig) -> anyhow::Result<()> {
    let Some(reasoning) = cfg.reasoning.as_deref() else {
        return Ok(());
    };
    let Some(entry) = lookup_provider_model(&cfg.default_provider, &cfg.default_model) else {
        return Ok(());
    };
    if entry.provider != PROVIDER_GEMINI {
        return Ok(());
    }
    validate_reasoning_effort(&cfg.default_provider, &cfg.default_model, reasoning)
}

pub(super) fn validate_runtime_inference_router_config(
    registry: &ExtensionRegistry,
    cfg: &RuntimeConfig,
) -> anyhow::Result<()> {
    if !cfg.inference_router.enabled {
        return Ok(());
    }
    let Some(router_id) = cfg.inference_router.router_id.as_deref() else {
        anyhow::bail!("inference_router.enabled requires inference_router.router");
    };
    if registry.inference_router(router_id).is_some() {
        return Ok(());
    }
    let available = registry
        .inference_routers
        .iter()
        .map(|router| router.id())
        .collect::<Vec<_>>()
        .join(", ");
    if available.is_empty() {
        anyhow::bail!("inference router {router_id:?} is not registered");
    }
    anyhow::bail!(
        "inference router {router_id:?} is not registered; available routers: {available}"
    );
}

pub(super) fn model_supports_reasoning(provider: &str, model: &str, effort: &str) -> bool {
    let model_ref = ModelRef::roder(provider, model);
    model_supports_reasoning_effort(&model_ref, effort)
}

pub(super) fn is_final_answer_phase(phase: Option<&str>) -> bool {
    phase.is_none_or(|phase| phase.is_empty() || phase == FINAL_ANSWER_PHASE)
}

pub(super) fn edit_tool_for_model<'a>(
    cfg: &'a RuntimeConfig,
    provider: &str,
    model: &str,
) -> Option<&'a str> {
    let model_ref = ModelRef::roder(provider, model);
    cfg.model_edit_tools
        .get(&model_ref)
        .map(String::as_str)
        .or_else(|| {
            cfg.model_profiles
                .get(&model_ref)
                .and_then(|profile| profile.edit_tool.as_deref())
        })
        .or_else(|| lookup_model_ref(&model_ref).and_then(|entry| entry.edit_tool))
        .or(Some(EDIT_TOOL_EDIT))
}

pub(crate) fn allowlist_permits(allowlist: &[String], tool_name: &str) -> bool {
    allowlist.is_empty() || allowlist.iter().any(|allowed| allowed == tool_name)
}

/// Canonical `<backend>/<provider>/<model_id>` profile resolution for the active turn.
///
/// Keying user overrides and built-in catalog lookups by `ModelRef` ensures
/// shared model IDs across providers (for example `cursor/claude-opus-4-8` vs
/// `anthropic/claude-opus-4-8`) never collide.
pub(super) fn model_profile_for_provider_model(
    cfg: &RuntimeConfig,
    provider: &str,
    model: &str,
) -> Option<ModelHarnessProfile> {
    let model_ref = ModelRef::roder(provider, model);
    cfg.model_profiles
        .get(&model_ref)
        .cloned()
        .or_else(|| built_in_model_profile(&model_ref))
}

pub(super) fn schema_policy_for_model(profile: Option<&ModelHarnessProfile>) -> ModelSchemaPolicy {
    profile
        .map(|profile| profile.schema_policy)
        .unwrap_or_default()
}

pub(super) fn model_profile_segment_metadata(
    profile: Option<&ModelHarnessProfile>,
    provider: &str,
    model: &str,
    segment: &str,
) -> serde_json::Value {
    let model_ref = ModelRef::roder(provider, model);
    serde_json::json!({
        "kind": MODEL_PROFILE_TRACE_KIND,
        "segment": segment,
        "modelRef": model_ref.to_string(),
        "backend": model_ref.backend,
        "provider": model_ref.provider,
        "model": model_ref.model_id,
        "profileModel": profile.map(|profile| profile.model.as_str()).unwrap_or(model),
        "editTool": profile.and_then(|profile| profile.edit_tool.as_deref()),
        "schemaPolicy": profile.map(|profile| profile.schema_policy),
        "instructionOverlay": profile.map(|profile| profile.instruction_overlay),
        "parallelToolCalls": profile.and_then(|profile| profile.parallel_tool_calls),
        "autoCompactTokenLimit": profile.and_then(|profile| profile.auto_compact_token_limit),
    })
}

pub(super) fn model_switch_summary(
    transcript: &[TranscriptItem],
    profile: Option<&ModelHarnessProfile>,
    provider: &str,
    model: &str,
    tools: &[roder_api::tools::ToolSpec],
) -> Option<String> {
    let previous = latest_model_profile_segment(transcript)?;
    let current_ref = ModelRef::roder(provider, model);
    let previous_ref = previous
        .get("modelRef")
        .and_then(serde_json::Value::as_str)
        .and_then(|raw| ModelRef::parse(raw).ok())
        .unwrap_or_else(|| {
            let prev_backend = previous
                .get("backend")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(roder_api::BACKEND_RODER);
            let prev_provider = previous
                .get("provider")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            let prev_model = previous
                .get("model")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            ModelRef {
                backend: prev_backend.to_string(),
                provider: prev_provider.to_string(),
                model_id: prev_model.to_string(),
            }
        });
    if previous_ref == current_ref {
        return None;
    }

    let previous_profile_model = previous
        .get("profileModel")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(&previous_ref.model_id);
    let previous_profile_ref = ModelRef {
        backend: previous_ref.backend.clone(),
        provider: previous_ref.provider.clone(),
        model_id: previous_profile_model.to_string(),
    };
    let current_profile_model = profile
        .map(|profile| profile.model.as_str())
        .unwrap_or(&current_ref.model_id);
    let current_profile_ref = ModelRef {
        backend: current_ref.backend.clone(),
        provider: current_ref.provider.clone(),
        model_id: current_profile_model.to_string(),
    };
    let previous_edit_tool = previous
        .get("editTool")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("none");
    let current_edit_tool = profile
        .and_then(|profile| profile.edit_tool.as_deref())
        .unwrap_or("none");
    let tool_names = tools
        .iter()
        .map(|tool| tool.name.as_str())
        .take(12)
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "{MODEL_SWITCH_SUMMARY_PREFIX} previous profile {previous_profile_ref} used edit tool {previous_edit_tool}. Current profile {current_profile_ref} uses edit tool {current_edit_tool}. Available tools now: {}.",
        if tool_names.is_empty() {
            "none"
        } else {
            &tool_names
        }
    ))
}

pub(super) fn latest_model_profile_segment(
    transcript: &[TranscriptItem],
) -> Option<&serde_json::Value> {
    transcript.iter().rev().find_map(|item| {
        let TranscriptItem::ProviderMetadata(value) = item else {
            return None;
        };
        (value.get("kind").and_then(serde_json::Value::as_str) == Some(MODEL_PROFILE_TRACE_KIND))
            .then_some(value)
    })
}

pub fn validate_edit_tool(value: &str) -> anyhow::Result<()> {
    match value.trim() {
        EDIT_TOOL_PATCH | EDIT_TOOL_EDIT => Ok(()),
        _ => anyhow::bail!(
            "unsupported edit_tool {value:?}; allowed values: {EDIT_TOOL_PATCH}, {EDIT_TOOL_EDIT}"
        ),
    }
}
