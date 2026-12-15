use roder_api::events::RoderEvent;
use roder_core::StartTurnRequest;
use roder_protocol::*;

use crate::protocol_contract::{protocol_turn_images, protocol_turn_message};
use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, not_found};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("turn/start", |s, p| {
            Box::pin(s.handle_protocol_turn_start(p))
        })
        .typed("turn/interrupt", |s, p| {
            Box::pin(s.handle_protocol_turn_interrupt(p))
        })
        .typed("turn/steer", |s, p| {
            Box::pin(s.handle_protocol_turn_steer(p))
        })
        .typed("turn/subagentTraces/list", |s, p| {
            Box::pin(s.handle_subagent_traces_list(p))
        })
        .typed("turn/subagentTrace/read", |s, p| {
            Box::pin(s.handle_subagent_trace_read(p))
        })
        .no_params("tools/list", |s| Box::pin(s.handle_tools_list()))
        .typed("tools/call", |s, p| Box::pin(s.handle_tool_call(p)))
        .typed("tools/resolve", |s, p| Box::pin(s.handle_tools_resolve(p)))
        .no_params("agents/list", |s| Box::pin(s.handle_agents_list()));
}

impl AppServer {
    async fn handle_tools_resolve(
        &self,
        params: ToolsResolveParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let resolved = self
            .runtime
            .resolve_external_tool_call(
                &params.request_id,
                roder_core::ExternalToolResolution {
                    output: params.output,
                    is_error: params.is_error,
                },
            )
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(ToolsResolveResult { resolved }).unwrap())
    }

    async fn handle_protocol_turn_start(
        &self,
        params: TurnStartParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let mcp_auth_token = params.mcp_auth_token.clone();
        let message = protocol_turn_message(&params.input, params.prompt);
        let images = protocol_turn_images(&params.input);
        if let Some(token) = mcp_auth_token.as_ref()
            && self
                .runtime
                .active_turn_for_thread(&params.thread_id)
                .await
                .is_some()
        {
            roder_api::mcp_auth::set_thread_token(params.thread_id.clone(), token.clone());
        }
        if let Some(turn_id) = self
            .runtime
            .steer_active_turn_if_present(&params.thread_id, &message, &images)
            .await
            .map_err(internal_error)?
        {
            /*
             * Steering injects a user message into the running turn; the
             * turn's InstructionBundle was fixed at turn/start, so a
             * developerContext sent here cannot reach the active turn and is
             * dropped. Hosts get it applied on the next turn/start.
             */
            return Ok(serde_json::to_value(TurnStartResult { turn_id }).unwrap());
        }

        let metadata = self
            .runtime
            .load_thread_metadata(&params.thread_id)
            .await
            .map_err(internal_error)?;
        let thread_selection = self
            .protocol_thread_model_from_metadata(&params.thread_id, metadata.as_ref())
            .await;
        let thread_manual_selection = thread_selection
            .as_ref()
            .filter(|selection| !selection.selection_mode.is_auto());
        let explicit_turn_model_selection =
            params.model_provider.is_some() || params.model.is_some();
        let (resolved_provider, resolved_model) = if explicit_turn_model_selection {
            let (provider, model) =
                crate::handlers::provider::resolve_native_backend_provider_model(
                    None,
                    params.model_provider.unwrap_or_default(),
                    params.model,
                )?;
            ((!provider.trim().is_empty()).then_some(provider), model)
        } else {
            (None, None)
        };
        let provider_override = resolved_provider.or_else(|| {
            (!explicit_turn_model_selection)
                .then(|| thread_manual_selection.map(|selection| selection.provider.clone()))
                .flatten()
        });
        let model_override = resolved_model.or_else(|| {
            (!explicit_turn_model_selection)
                .then(|| thread_manual_selection.map(|selection| selection.model.clone()))
                .flatten()
        });
        let reasoning_override = params.reasoning.or_else(|| {
            (!explicit_turn_model_selection)
                .then(|| thread_manual_selection.and_then(|selection| selection.reasoning.clone()))
                .flatten()
        });
        let title_request = (self.automatic_thread_titles
            && metadata.as_ref().is_some_and(|m| {
                m.title.is_none()
                    && m.message_count == 0
                    && m.parent_thread_id.is_none()
                    && m.external_tools.is_empty()
            }))
        .then(|| {
            (
                message.clone(),
                provider_override.clone(),
                model_override.clone(),
            )
        });
        let workspace = if let Some(metadata) = metadata {
            self.runtime
                .prepare_stored_thread_for_turn(&params.thread_id)
                .await
                .map_err(internal_error)?;
            metadata.workspace
        } else {
            self.protocol_threads
                .read()
                .await
                .get(&params.thread_id)
                .map(|thread| thread.cwd.clone())
                .ok_or_else(|| not_found(format!("thread not found: {}", params.thread_id)))?
        };
        if let Some(token) = mcp_auth_token {
            roder_api::mcp_auth::set_thread_token(params.thread_id.clone(), token);
        }
        if let Some(policy_mode) = params.policy_mode
            && self
                .runtime
                .effective_policy_mode_for_thread(&params.thread_id)
                .await
                != policy_mode
        {
            self.runtime
                .set_thread_policy_mode(&params.thread_id, policy_mode)
                .await
                .map_err(internal_error)?;
        }
        let turn_id = self
            .runtime
            .start_turn(StartTurnRequest {
                thread_id: params.thread_id.clone(),
                message,
                images,
                provider_override,
                model_override,
                reasoning_override,
                workspace,
                instructions: self.turn_instructions(params.supports_a2ui),
                developer_context: params.developer_context,
                task_ledger_required: params.task_ledger_required,
                service_tier_override: params.service_tier,
            })
            .await
            .map_err(internal_error)?;
        if let Some((message, provider, model)) = title_request {
            let runtime = self.runtime.clone();
            let notifications = self.protocol_notifications.clone();
            let thread_id = params.thread_id;
            tokio::spawn(async move {
                if let Ok(Some(name)) = runtime
                    .generate_thread_title(&thread_id, &message, provider, model)
                    .await
                {
                    let _ = notifications.send(crate::notifications::protocol_notification(
                        "thread/name/updated",
                        ThreadRenameResult { thread_id, name },
                    ));
                }
            });
        }
        Ok(serde_json::to_value(TurnStartResult { turn_id }).unwrap())
    }

    async fn handle_protocol_turn_interrupt(
        &self,
        params: TurnInterruptParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let turn_id = if let Some(turn_id) = params.turn_id.clone() {
            turn_id
        } else {
            self.runtime
                .active_turn_for_thread(&params.thread_id)
                .await
                .ok_or_else(|| JsonRpcError {
                    code: -32602,
                    message: format!("no active turn for thread {:?}", params.thread_id),
                    data: None,
                })?
        };
        self.runtime
            .interrupt_turn(params.thread_id.clone(), turn_id.clone())
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(TurnInterruptResult {
            turn_id: Some(turn_id),
            cleared_queue: None,
        })
        .unwrap())
    }

    async fn handle_protocol_turn_steer(
        &self,
        params: TurnSteerParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let turn_id = params.expected_turn_id;
        self.runtime
            .steer_turn(
                params.thread_id,
                turn_id.clone(),
                protocol_turn_message(&params.input, params.prompt),
                protocol_turn_images(&params.input),
            )
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(TurnSteerResult { turn_id }).unwrap())
    }

    async fn handle_tools_list(&self) -> Result<serde_json::Value, JsonRpcError> {
        Ok(serde_json::to_value(ToolsListResult {
            tools: self.runtime.tool_specs().await,
        })
        .unwrap())
    }

    async fn handle_tool_call(
        &self,
        params: ToolCallParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        if !matches!(
            params.tool_name.as_str(),
            "get_goal" | "create_goal" | "update_goal"
        ) {
            return Err(JsonRpcError {
                code: -32602,
                message: format!("tool cannot be called directly: {}", params.tool_name),
                data: None,
            });
        }

        let result = self
            .runtime
            .execute_workflow_tool(params.thread_id, &params.tool_name, params.arguments)
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(ToolCallResult {
            text: result.text,
            data: result.data,
            is_error: result.is_error,
        })
        .unwrap())
    }

    async fn handle_agents_list(&self) -> Result<serde_json::Value, JsonRpcError> {
        Ok(serde_json::to_value(AgentsListResult {
            agents: self
                .runtime
                .subagent_definitions()
                .into_iter()
                .map(|definition| AgentDescriptor {
                    agent_type: definition.agent_type,
                    description: definition.description,
                    tools: definition.tools,
                    model: definition.model,
                    permission_mode: definition.permission_mode,
                    max_turns: definition.max_turns,
                    max_result_chars: definition.max_result_chars,
                })
                .collect(),
        })
        .unwrap())
    }

    async fn handle_subagent_traces_list(
        &self,
        params: SubagentTracesListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let snapshot = self
            .runtime
            .load_thread(&params.thread_id)
            .await
            .map_err(internal_error)?;
        let Some(snapshot) = snapshot else {
            return Ok(
                serde_json::to_value(SubagentTracesListResult { traces: Vec::new() }).unwrap(),
            );
        };

        let mut order = Vec::new();
        let mut traces = std::collections::HashMap::new();
        for envelope in snapshot.events {
            match envelope.event {
                RoderEvent::SubagentTraceCreated(event)
                    if event.summary.parent.thread_id == params.thread_id
                        && event.summary.parent.turn_id == params.turn_id =>
                {
                    if !traces.contains_key(&event.summary.trace_id) {
                        order.push(event.summary.trace_id.clone());
                    }
                    traces.insert(event.summary.trace_id.clone(), event.summary);
                }
                RoderEvent::SubagentTraceCompleted(event)
                    if event.summary.parent.thread_id == params.thread_id
                        && event.summary.parent.turn_id == params.turn_id =>
                {
                    if !traces.contains_key(&event.summary.trace_id) {
                        order.push(event.summary.trace_id.clone());
                    }
                    traces.insert(event.summary.trace_id.clone(), event.summary);
                }
                RoderEvent::SubagentTraceFailed(event)
                    if event.summary.parent.thread_id == params.thread_id
                        && event.summary.parent.turn_id == params.turn_id =>
                {
                    if !traces.contains_key(&event.summary.trace_id) {
                        order.push(event.summary.trace_id.clone());
                    }
                    traces.insert(event.summary.trace_id.clone(), event.summary);
                }
                _ => {}
            }
        }

        let traces = order
            .into_iter()
            .filter_map(|trace_id| traces.remove(&trace_id))
            .collect();
        Ok(serde_json::to_value(SubagentTracesListResult { traces }).unwrap())
    }

    async fn handle_subagent_trace_read(
        &self,
        params: SubagentTraceReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let snapshot = self
            .runtime
            .load_thread(&params.thread_id)
            .await
            .map_err(internal_error)?;
        let Some(snapshot) = snapshot else {
            return Ok(serde_json::to_value(SubagentTraceReadResult {
                trace_id: params.trace_id,
                events: Vec::new(),
                next_offset: None,
            })
            .unwrap());
        };
        let all_events = snapshot
            .events
            .into_iter()
            .filter_map(|envelope| match envelope.event {
                RoderEvent::SubagentTraceDelta(event)
                    if event.delta.trace_id == params.trace_id =>
                {
                    Some(event.delta)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let offset = params.offset.min(all_events.len());
        let limit = params.limit.unwrap_or(100).max(1);
        let end = offset.saturating_add(limit).min(all_events.len());
        let next_offset = (end < all_events.len()).then_some(end);
        let events = all_events[offset..end].to_vec();

        Ok(serde_json::to_value(SubagentTraceReadResult {
            trace_id: params.trace_id,
            events,
            next_offset,
        })
        .unwrap())
    }
}
