use roder_api::inference::{
    AgentInferenceRequest, InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig,
    RuntimeHints, SpeedPolicyDecision,
};
use roder_api::inference_routing::InferenceRoutingDecision;
use roder_api::tools::{ToolChoice, ToolSpec};

use super::turn_driver::TurnState;
use super::*;

pub(super) fn round_instructions(
    mut instructions: InstructionBundle,
    overrides: &ThreadTurnOverrides,
    developer_context: Option<&str>,
    profile: RuntimeProfile,
    model_profile: Option<&ModelHarnessProfile>,
) -> InstructionBundle {
    if let Some(extra) = &overrides.developer_instructions {
        instructions = apply_thread_developer_instructions(instructions, extra);
    }
    if let Some(context) = developer_context {
        instructions = apply_turn_developer_context(instructions, context);
    }
    instructions = apply_runtime_profile(instructions, profile);
    if let Some(profile) = model_profile {
        instructions = apply_model_instruction_overlay(instructions, profile);
    }
    instructions
}

pub(super) struct BuiltRoundRequest {
    pub(super) request: AgentInferenceRequest,
    pub(super) compaction_instructions: InstructionBundle,
}

pub(super) struct RoundModelSelection {
    pub(super) engine: Arc<dyn InferenceEngine>,
    pub(super) tools: Vec<ToolSpec>,
    pub(super) tool_images: ToolImages,
    pub(super) capabilities_tool_calls: bool,
    pub(super) capabilities_image_input: bool,
    pub(super) routing_reasoning: Option<ReasoningConfig>,
    pub(super) routing_decision: Option<InferenceRoutingDecision>,
}

impl Runtime {
    pub(super) async fn route_round_model(
        &self,
        state: &mut TurnState,
        round_index: usize,
    ) -> anyhow::Result<RoundModelSelection> {
        let mut routing_tools: Option<(String, String, Vec<ToolSpec>)> = None;
        let mut routing_reasoning = None;
        let mut routing_decision = None;

        if let Some((forced_selection, forced_reasoning)) = state.forced_round_selection.take() {
            state.provider = forced_selection.provider;
            state.model = forced_selection.model;
            routing_reasoning = forced_reasoning;
        } else if state.turn_inference_router.is_active() {
            if state.routing_candidates.is_none() {
                state.routing_candidates =
                    Some(collect_inference_routing_candidates(&self.registry).await);
            }
            let pre_tools = self.filtered_tool_specs(
                &state.cfg,
                &state.model,
                &state.provider,
                state.model_profile.as_ref(),
                &state.thread_overrides.tool_allowlist,
                &state.thread_overrides.external_tools,
            );
            let prior_failures =
                transcript_failure_count_since(&state.transcript, state.routing_transcript_start)
                    .max(state.reliability.tool_failure_count())
                    .saturating_add(state.provider_stream_retry_attempts);
            let extra_signals = super::model_fallback::exclusion_signals(state);
            let routing_selection = route_inference_selection(
                &self.registry,
                &state.turn_inference_router,
                InferenceRoutingRequest {
                    thread_id: &state.req.thread_id,
                    turn_id: &state.turn_id,
                    round_index: round_index as u32,
                    runtime_profile: state.runtime_profile,
                    phase: state.speed_policy.phase(),
                    profile: state.turn_inference_router_profile.as_deref(),
                    default_selection: ModelSelection::roder(
                        state.default_provider.clone(),
                        state.default_model.clone(),
                    ),
                    transcript: &state.transcript,
                    tools: &pre_tools,
                    candidates: state.routing_candidates.as_deref(),
                    extra_signals: &extra_signals,
                    prior_failures,
                    prior_escalations: state.routing_escalations,
                },
            )
            .await;
            if let Some(decision) = routing_selection.decision.clone() {
                if matches!(decision.outcome, InferenceRoutingOutcome::Escalated) {
                    state.routing_escalations = state.routing_escalations.saturating_add(1);
                }
                self.emit(RoderEvent::InferenceRoutingDecision(
                    InferenceRoutingDecisionEvent {
                        thread_id: state.req.thread_id.clone(),
                        turn_id: state.turn_id.clone(),
                        round_index: round_index as u32,
                        default_selection: ModelSelection::roder(
                            state.default_provider.clone(),
                            state.default_model.clone(),
                        ),
                        selected_selection: routing_selection.selection.clone(),
                        decision,
                        timestamp: OffsetDateTime::now_utc(),
                    },
                ))
                .await;
            }
            routing_tools = Some((state.provider.clone(), state.model.clone(), pre_tools));
            state.provider = routing_selection.selection.provider;
            state.model = routing_selection.selection.model;
            routing_reasoning = routing_selection.reasoning;
            routing_decision = routing_selection.decision;
        } else {
            if state.provider != state.default_provider {
                state.provider = state.default_provider.clone();
            }
            if state.model != state.default_model {
                state.model = state.default_model.clone();
            }
        }

        let engine = self.engine_for(&state.provider)?;
        let capabilities = engine.capabilities();
        let tool_images = ToolImages::for_engine(engine.as_ref(), &state.model);
        state.model_profile =
            model_profile_for_provider_model(&state.cfg, &state.provider, &state.model);
        let tools = if capabilities.tool_calls {
            match routing_tools {
                Some((prov, mdl, specs)) if prov == state.provider && mdl == state.model => specs,
                _ => self.filtered_tool_specs(
                    &state.cfg,
                    &state.model,
                    &state.provider,
                    state.model_profile.as_ref(),
                    &state.thread_overrides.tool_allowlist,
                    &state.thread_overrides.external_tools,
                ),
            }
        } else {
            Vec::new()
        };

        Ok(RoundModelSelection {
            engine,
            tools,
            tool_images,
            capabilities_tool_calls: capabilities.tool_calls,
            capabilities_image_input: capabilities.image_input,
            routing_reasoning,
            routing_decision,
        })
    }

    pub(super) async fn maybe_append_model_switch_summary(
        &self,
        state: &mut TurnState,
        tools: &[ToolSpec],
    ) -> anyhow::Result<()> {
        let already_matches = state
            .model_switch_summary_selection
            .as_ref()
            .is_some_and(|sel| sel.provider == state.provider && sel.model == state.model);
        if already_matches {
            return Ok(());
        }
        if let Some(summary) = model_switch_summary(
            &state.transcript,
            state.model_profile.as_ref(),
            &state.provider,
            &state.model,
            tools,
        ) {
            let item = TranscriptItem::UserMessage(UserMessage::text(summary));
            self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                .await?;
            state.transcript.push(item);
        }
        state.model_switch_summary_selection = Some(ModelSelection::roder(
            state.provider.clone(),
            state.model.clone(),
        ));
        Ok(())
    }
}

pub(super) struct RoundRequestParams<'a> {
    pub(super) tools: Vec<ToolSpec>,
    pub(super) tool_choice: ToolChoice,
    pub(super) parallel_tool_calls: bool,
    pub(super) tool_images: ToolImages,
    pub(super) capabilities_tool_calls: bool,
    pub(super) request_reasoning: ReasoningConfig,
    pub(super) speed_policy_decision: Option<SpeedPolicyDecision>,
    pub(super) routing_decision: Option<&'a InferenceRoutingDecision>,
}

impl Runtime {
    pub(super) async fn build_round_request(
        &self,
        state: &TurnState,
        params: RoundRequestParams<'_>,
    ) -> anyhow::Result<BuiltRoundRequest> {
        let RoundRequestParams {
            tools,
            tool_choice,
            parallel_tool_calls,
            tool_images,
            capabilities_tool_calls,
            request_reasoning,
            speed_policy_decision,
            routing_decision,
        } = params;
        let mut instructions = round_instructions(
            state.req.instructions.clone(),
            &state.thread_overrides,
            state.req.developer_context.as_deref(),
            state.runtime_profile,
            state.model_profile.as_ref(),
        );
        let has_task_ledger = transcript_has_task_ledger(&state.transcript);
        if state.req.task_ledger_required
            && state.runtime_profile == RuntimeProfile::Eval
            && !has_task_ledger
        {
            instructions = apply_task_ledger_required(instructions);
        }
        let effective_policy_mode = self
            .effective_policy_mode_for_thread(&state.req.thread_id)
            .await;
        if state.agent_swarm_mode_active {
            instructions = apply_agent_swarm_mode(instructions);
        }
        // Selecting swarm opts into delegation independently of reasoning effort.
        let active_model_ref = ModelRef::roder(&state.provider, &state.model);
        let model_has_ultra_effort =
            model_supports_reasoning_effort(&active_model_ref, REASONING_ULTRA);
        let effort_is_ultra = request_reasoning.level.as_deref() == Some(REASONING_ULTRA);
        let proactive_multi_agent =
            state.agent_swarm_mode_active || state.ultra_mode_active || effort_is_ultra;
        if state.agent_swarm_mode_active || state.ultra_mode_active || model_has_ultra_effort {
            instructions = apply_codex_multi_agent_mode(instructions, proactive_multi_agent);
        }
        let compaction_instructions = instructions.clone();
        if state.provider == roder_api::PROVIDER_CODEX
            && request_reasoning.level.as_deref() == Some(roder_api::REASONING_PERSISTENT)
            && let Some(deadline) = state.turn_deadline
        {
            let context = instructions.developer_context.get_or_insert_default();
            context.push_str(&format!(
                "\n<persistent_mode>Keep working toward the user's goal, testing and improving the result before finishing. The task deadline is {deadline}.</persistent_mode>\n<current_time_reminder>{}</current_time_reminder>",
                OffsetDateTime::now_utc()
            ));
        }
        instructions = self
            .goals
            .apply_goal_instructions(&state.req.thread_id, instructions, effective_policy_mode)
            .await?;

        let mut request_metadata = serde_json::json!({});
        if let Some(decision) = &speed_policy_decision {
            request_metadata["speedPolicy"] = serde_json::json!(decision);
        }
        if let Some(decision) = routing_decision {
            request_metadata["inferenceRouting"] = serde_json::json!(decision);
        }
        if let Some(remaining) = deadline_remaining_seconds(state.turn_deadline) {
            request_metadata["deadlineRemainingSeconds"] = serde_json::json!(remaining);
        }
        if let Some(profile) = &state.model_profile {
            let profile_ref = profile.model_ref();
            request_metadata["modelProfile"] = serde_json::json!({
                "modelRef": profile_ref.to_string(),
                "backend": profile_ref.backend,
                "provider": profile_ref.provider,
                "model": profile.model,
                "editTool": profile.edit_tool,
                "schemaPolicy": profile.schema_policy,
                "instructionOverlay": profile.instruction_overlay,
                "parallelToolCalls": profile.parallel_tool_calls,
                "autoCompactTokenLimit": profile.auto_compact_token_limit,
            });
        }

        let task_ledger_required_this_round = state.req.task_ledger_required
            && state.runtime_profile == RuntimeProfile::Eval
            && !state.deadline_finalization_requested
            && !has_task_ledger;
        let task_ledger_tools = (capabilities_tool_calls && task_ledger_required_this_round)
            .then(|| self.task_ledger_tool_specs(state.model_profile.as_ref()))
            .filter(|specs| !specs.is_empty());
        let (request_tools, request_tool_choice) = if state.deadline_finalization_requested {
            (Vec::new(), ToolChoice::None)
        } else if let Some(ledger_tools) = task_ledger_tools {
            (
                ledger_tools,
                ToolChoice::Specific(TASK_LEDGER_TOOL_NAME.to_string()),
            )
        } else {
            (tools, tool_choice)
        };

        // Tool guidance describes the tools this request can call, which is
        // fewer than `tools` on a deadline finalization or forced ledger round.
        instructions = apply_parallel_web_tools(
            instructions,
            request_tools.iter().map(|spec| spec.name.as_str()),
        );
        instructions = apply_browser_routing(
            instructions,
            request_tools.iter().map(|spec| spec.name.as_str()),
        );
        crate::instructions::desktop::apply(&mut instructions, &request_tools);

        if state.deadline_finalization_requested {
            request_metadata["deadlineFinalization"] = serde_json::json!({
                "reserveSeconds": state.deadline_finalization_reserve,
                "remainingSeconds": deadline_remaining_seconds(state.turn_deadline),
            });
        } else if state.deadline_scoreable_completion_requested {
            request_metadata["deadlineScoreableCompletion"] = serde_json::json!({
                "reserveSeconds": state.deadline_finalization_reserve,
                "remainingSeconds": deadline_remaining_seconds(state.turn_deadline),
            });
        }

        let mut request_reliability: ReliabilityRequestPolicy =
            state.cfg.reliability.clone().into();
        request_reliability.provider_retry_max_attempts = request_reliability
            .provider_retry_max_attempts
            .saturating_sub(state.provider_stream_retry_attempts)
            .max(1);

        // The context setting can change while a turn is running.
        let live_cfg = self.status().await;
        let context_window = roder_api::catalog::effective_model_context_window(
            &state.provider,
            &state.model,
            live_cfg.model_context_window,
        );
        let auto_compact_token_limit = if state.provider == roder_api::catalog::PROVIDER_OPENAI {
            if let Some((_, threshold)) = crate::context_window::model_context_budgets(
                &live_cfg,
                &state.provider,
                &state.model,
            ) {
                (threshold > 0).then_some(threshold)
            } else {
                server_side_compaction_threshold(&live_cfg, &state.provider, &state.model)
            }
        } else if state.provider != roder_api::catalog::PROVIDER_CODEX {
            server_side_compaction_threshold(&live_cfg, &state.provider, &state.model)
        } else {
            None
        };

        let request = AgentInferenceRequest {
            model: ModelSelection::roder(state.provider.clone(), state.model.clone()),
            instructions,
            transcript: crate::tool_result_images::request_transcript(
                &state.transcript,
                tool_images,
            ),
            tools: request_tools,
            tool_choice: request_tool_choice,
            reasoning: request_reasoning,
            output: OutputConfig::default(),
            runtime: RuntimeHints {
                context_window,
                auto_compact_token_limit,
                profile: state.runtime_profile,
                parallel_tool_calls: Some(parallel_tool_calls),
                prompt_cache_key: Some(state.req.thread_id.clone()),
                hosted_web_search: state.cfg.hosted_web_search.clone(),
                tool_search: tool_search_for_provider_model(
                    &state.cfg,
                    &state.provider,
                    &state.model,
                ),
                speed_policy: speed_policy_decision,
                reliability: Some(request_reliability),
                deadline_remaining_seconds: deadline_remaining_seconds(state.turn_deadline),
                service_tier: state
                    .req
                    .service_tier_override
                    .clone()
                    .or_else(|| state.thread_overrides.service_tier.clone()),
                verbosity: state.cfg.verbosity.clone(),
                workspace: (!state.req.workspace.trim().is_empty())
                    .then(|| std::path::PathBuf::from(&state.req.workspace)),
                ..RuntimeHints::default()
            },
            metadata: request_metadata,
        };

        Ok(BuiltRoundRequest {
            request,
            compaction_instructions,
        })
    }

    /// Saves a transcript-free request template for out-of-band compaction
    /// without cloning `request.transcript`.
    pub(super) async fn store_compaction_template(
        &self,
        thread_id: &ThreadId,
        request: &AgentInferenceRequest,
        compaction_instructions: InstructionBundle,
    ) {
        let compaction_template = AgentInferenceRequest {
            model: request.model.clone(),
            instructions: compaction_instructions,
            transcript: Vec::new(),
            tools: request.tools.clone(),
            tool_choice: request.tool_choice.clone(),
            reasoning: request.reasoning.clone(),
            output: request.output.clone(),
            runtime: request.runtime.clone(),
            metadata: request.metadata.clone(),
        };
        self.compaction_templates
            .write()
            .await
            .insert(thread_id.clone(), compaction_template);
    }
}
