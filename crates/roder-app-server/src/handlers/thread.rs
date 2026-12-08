use roder_api::thread::ThreadListOptions;
use roder_core::Runtime;
use roder_protocol::*;

use crate::notifications;
use crate::protocol_contract::{
    idle_thread_status, protocol_thread_from_metadata, protocol_turns_from_snapshot,
};
use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, invalid_params, invalid_params_error};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("thread/list", |s, p| Box::pin(s.handle_thread_list(p)))
        .typed("thread/start", |s, p| Box::pin(s.handle_thread_start(p)))
        .typed("thread/history/read", |s, p| {
            Box::pin(s.handle_thread_history_read(p))
        })
        .typed("thread/resume", |s, p| Box::pin(s.handle_thread_resume(p)))
        .typed("thread/read", |s, p| Box::pin(s.handle_thread_read(p)))
        .typed("thread/unload", |s, p| Box::pin(s.handle_thread_unload(p)))
        .typed("thread/goal/get", |s, p| {
            Box::pin(s.handle_thread_goal_get(p))
        })
        .typed("thread/goal/set", |s, p| {
            Box::pin(s.handle_thread_goal_set(p))
        })
        .typed("thread/goal/clear", |s, p| {
            Box::pin(s.handle_thread_goal_clear(p))
        })
        .typed("thread/compact", |s, p| {
            Box::pin(s.handle_thread_compact(p))
        })
        .typed("thread/archive", |s, p| {
            Box::pin(s.handle_thread_archive(p))
        })
        .typed("thread/fork", |s, p| Box::pin(s.handle_thread_fork(p)))
        .typed("thread/fork_status", |s, p| {
            Box::pin(s.handle_thread_fork_status(p))
        })
        .typed("thread/remove_fork", |s, p| {
            Box::pin(s.handle_thread_remove_fork(p))
        })
        .typed("thread/attach", |s, p| {
            Box::pin(s.handle_roadmap_thread_attach(p))
        })
        .typed("thread/roadmap/open", |s, p| {
            Box::pin(s.handle_thread_roadmap_open(p))
        })
        .optional_object("thread/state", |s, p| Box::pin(s.handle_thread_state(p)))
        .typed("thread/set_mode", |s, p| {
            Box::pin(s.handle_thread_set_mode(p))
        })
        .typed("thread/set_agent_swarm_mode", |s, p| {
            Box::pin(s.handle_thread_set_agent_swarm_mode(p))
        })
        .typed("thread/set_service_tier", |s, p| {
            Box::pin(s.handle_thread_set_service_tier(p))
        })
        .typed("thread/set_ultra_mode", |s, p| {
            Box::pin(s.handle_thread_set_ultra_mode(p))
        })
        .typed("thread/exit_plan", |s, p| {
            Box::pin(s.handle_thread_exit_plan(p))
        })
        .typed("thread/resolve_approval", |s, p| {
            Box::pin(s.handle_thread_resolve_approval(p))
        })
        .typed("thread/resolve_user_input", |s, p| {
            Box::pin(s.handle_thread_resolve_user_input(p))
        })
        .typed("thread/events/subscribe", |s, p| {
            Box::pin(s.handle_thread_event_subscribe(p))
        })
        .typed("thread/events/list", |s, p| {
            Box::pin(s.handle_thread_event_list(p))
        })
        .typed("thread/events/cancel", |s, p| {
            Box::pin(s.handle_thread_event_cancel(p))
        })
        .typed("thread/events/publish", |s, p| {
            Box::pin(s.handle_thread_event_publish(p))
        });
}

impl AppServer {
    async fn handle_thread_list(
        &self,
        params: ThreadListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let requested_limit = params.limit;
        let requested_cursor = params.cursor.clone();
        let include_unpaged_protocol_threads =
            requested_limit.is_none() && requested_cursor.is_none();
        let page = self
            .runtime
            .list_threads_page(ThreadListOptions {
                limit: params.limit,
                cursor: params.cursor,
            })
            .await
            .map_err(internal_error)?;
        let mut threads = Vec::new();
        for metadata in page.threads {
            threads.push(
                self.protocol_thread_from_metadata_with_live_status(metadata, None)
                    .await,
            );
        }
        if threads.is_empty() && (requested_limit.is_some() || requested_cursor.is_some()) {
            let mut protocol_threads = self
                .protocol_threads
                .read()
                .await
                .values()
                .cloned()
                .collect::<Vec<_>>();
            protocol_threads.sort_by(|left, right| {
                right
                    .updated_at
                    .cmp(&left.updated_at)
                    .then_with(|| right.id.cmp(&left.id))
            });
            let start = requested_cursor
                .as_deref()
                .and_then(|cursor| cursor.parse::<usize>().ok())
                .unwrap_or(0)
                .min(protocol_threads.len());
            let limit = requested_limit.unwrap_or(protocol_threads.len());
            let end = start.saturating_add(limit).min(protocol_threads.len());
            let next_cursor = (end < protocol_threads.len()).then(|| end.to_string());
            let backwards_cursor = (start > 0).then(|| start.saturating_sub(limit).to_string());
            for thread in protocol_threads.into_iter().skip(start).take(end - start) {
                threads.push(self.thread_with_live_status(thread).await);
            }
            return Ok(serde_json::to_value(ThreadListResult {
                data: threads,
                next_cursor,
                backwards_cursor,
            })
            .unwrap());
        }
        if include_unpaged_protocol_threads {
            let protocol_threads = self
                .protocol_threads
                .read()
                .await
                .values()
                .cloned()
                .collect::<Vec<_>>();
            for thread in protocol_threads {
                if !threads.iter().any(|candidate| candidate.id == thread.id) {
                    threads.push(self.thread_with_live_status(thread).await);
                }
            }
        }
        Ok(serde_json::to_value(ThreadListResult {
            data: threads,
            next_cursor: page.next_cursor,
            backwards_cursor: page.backwards_cursor,
        })
        .unwrap())
    }

    async fn handle_thread_start(
        &self,
        params: ThreadStartParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let ThreadStartParams {
            selection,
            model,
            model_provider,
            reasoning,
            workspace_id,
            root_id,
            cwd,
            tool_allowlist,
            developer_instructions,
            service_tier,
            external_tools,
            mcp_auth_token,
            runner,
            ephemeral: _,
        } = params;
        /*
         * An empty allowlist means "no filtering" internally (`allowlist_permits`), the
         * inverse of the deny-all a host computing the list dynamically expects, and
         * `thread/read` cannot distinguish `[]` from absent (the field skips
         * serialization when empty). Reject it instead of failing open.
         */
        if tool_allowlist.as_ref().is_some_and(Vec::is_empty) {
            return Err(invalid_params(
                "toolAllowlist must be omitted or non-empty; an empty array would advertise every tool",
            ));
        }
        let cfg = self.runtime.status().await;
        let requested_selection = if let Some(selection) = selection {
            self.resolve_model_select_choice(selection, false).await?.0
        } else if is_auto_selection(model_provider.as_deref(), model.as_deref()) {
            let auto = roder_protocol::ModelSelectChoice::Auto {
                option_id: roder_api::catalog::MODEL_AUTO.to_string(),
            };
            self.resolve_model_select_choice(auto, false).await?.0
        } else if model_provider.is_some() || model.is_some() || reasoning.is_some() {
            let (provider, model) =
                crate::handlers::provider::resolve_native_backend_provider_model(
                    None,
                    model_provider.clone().unwrap_or_default(),
                    model.clone(),
                )?;
            let provider = if provider.trim().is_empty() {
                cfg.default_provider.clone()
            } else {
                provider
            };
            self.resolve_manual_model_selection(provider, model, reasoning.clone(), false)
                .await?
                .0
        } else {
            self.default_protocol_model_selection().await
        };
        let model = requested_selection.model.clone();
        let model_provider = requested_selection.provider.clone();
        let reasoning = match requested_selection.reasoning.clone() {
            Some(reasoning) => reasoning,
            None => Runtime::effective_reasoning_for_config(&cfg),
        };
        let resolved = self
            .workspaces
            .resolve_root(cfg.workspace.clone(), &workspace_id, root_id.as_deref())
            .await?;
        let cwd = crate::workspaces::validate_cwd(&resolved.root, cwd)?;
        let runner = runner.map(|runner| roder_core::ThreadRunnerSelection {
            provider_id: runner.provider_id,
            config: runner.config.unwrap_or_else(|| serde_json::json!({})),
            workspace: runner.workspace,
            read_roots: runner.read_roots,
        });
        if let Some(runner) = runner.clone() {
            self.runtime
                .validate_thread_runner_selection(runner)
                .await
                .map_err(invalid_params_error)?;
        }
        let metadata = self
            .runtime
            .create_thread_with(roder_core::CreateThreadRequest {
                title: None,
                workspace: cwd.clone(),
                workspace_id: Some(resolved.workspace.id.clone()),
                root_id: Some(resolved.root.id.clone()),
                provider: Some(model_provider.clone()),
                model: Some(model.clone()),
                selection_mode: Some(requested_selection.selection_mode.clone()),
                tool_allowlist: tool_allowlist.unwrap_or_default(),
                developer_instructions,
                service_tier,
                external_tools: external_tools.unwrap_or_default(),
                runner,
            })
            .await
            .map_err(internal_error)?;
        let thread = protocol_thread_from_metadata(metadata, None, idle_thread_status());
        self.protocol_threads
            .write()
            .await
            .insert(thread.id.clone(), thread.clone());
        // Record the per-thread MCP credential so this thread's MCP tool calls
        // authenticate as the client-supplied (scoped) identity.
        if let Some(token) = mcp_auth_token {
            roder_api::mcp_auth::set_thread_token(thread.id.clone(), token);
        }
        self.set_thread_model_selection(&thread.id, requested_selection.clone())
            .await?;
        let _ = self
            .protocol_notifications
            .send(notifications::thread_started_notification(thread.clone()));
        Ok(serde_json::to_value(ThreadStartResult {
            thread,
            model,
            model_provider,
            reasoning,
            selection_mode: Some(requested_selection.selection_mode),
            cwd,
            workspace_id: resolved.workspace.id,
            root_id: resolved.root.id,
        })
        .unwrap())
    }

    async fn handle_thread_read(
        &self,
        params: ThreadReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let thread = if params.include_turns {
            let snapshot = self
                .runtime
                .load_thread(&params.thread_id)
                .await
                .map_err(internal_error)?;
            snapshot.and_then(|snapshot| {
                let turns = Some(protocol_turns_from_snapshot(&snapshot));
                snapshot.metadata.map(|metadata| (metadata, turns))
            })
        } else {
            self.runtime
                .load_thread_metadata(&params.thread_id)
                .await
                .map_err(internal_error)?
                .map(|metadata| (metadata, None))
        };
        let thread = match thread {
            Some((metadata, turns)) => Some(
                self.protocol_thread_from_metadata_with_live_status(metadata, turns)
                    .await,
            ),
            None => None,
        };
        let thread = if thread.is_some() {
            thread
        } else {
            let metadata = self
                .runtime
                .list_threads()
                .await
                .map_err(internal_error)?
                .into_iter()
                .find(|metadata| metadata.thread_id == params.thread_id);
            match metadata {
                Some(metadata) => Some(
                    self.protocol_thread_from_metadata_with_live_status(
                        metadata,
                        params.include_turns.then(Vec::new),
                    )
                    .await,
                ),
                None => None,
            }
        };
        let thread = if thread.is_some() {
            thread
        } else {
            let thread = self
                .protocol_threads
                .read()
                .await
                .get(params.thread_id.as_str())
                .cloned();
            match thread {
                Some(mut thread) => {
                    if params.include_turns && thread.turns.is_none() {
                        thread.turns = Some(Vec::new());
                    }
                    Some(self.thread_with_live_status(thread).await)
                }
                None => None,
            }
        };
        let lifecycle = if thread.is_some() {
            self.runtime
                .turn_lifecycle_snapshot(&params.thread_id)
                .await
                .map_err(internal_error)?
        } else {
            Default::default()
        };
        Ok(serde_json::to_value(ThreadReadResult { thread, lifecycle }).unwrap())
    }

    async fn handle_thread_archive(
        &self,
        params: ThreadArchiveParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let archived = self
            .runtime
            .archive_thread(&params.thread_id)
            .await
            .map_err(internal_error)?;
        self.protocol_threads
            .write()
            .await
            .remove(&params.thread_id);
        self.protocol_thread_models
            .write()
            .await
            .remove(&params.thread_id);
        roder_api::mcp_auth::clear_thread_token(&params.thread_id);
        Ok(serde_json::to_value(ThreadArchiveResult {
            thread_id: params.thread_id,
            archived,
        })
        .unwrap())
    }

    async fn handle_thread_set_agent_swarm_mode(
        &self,
        params: ThreadSetAgentSwarmModeParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        // A `threadId` scopes the toggle to a single thread (so it does not leak
        // into other threads sharing the runtime); without it the runtime-global
        // default is toggled, preserving the legacy behavior.
        let enabled = if let Some(thread_id) = params.thread_id.as_deref() {
            self.runtime
                .set_agent_swarm_mode_for_thread(thread_id, params.enabled, params.trigger)
                .await
        } else {
            self.runtime
                .set_agent_swarm_mode(params.enabled, params.trigger)
                .await
                .map_err(internal_error)?
                .agent_swarm_mode
        };
        Ok(serde_json::to_value(ThreadSetAgentSwarmModeResult {
            enabled,
            thread_id: params.thread_id,
        })
        .unwrap())
    }

    async fn handle_thread_set_ultra_mode(
        &self,
        params: ThreadSetUltraModeParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        // A `threadId` scopes the toggle to a single thread (so it does not leak
        // into other threads sharing the runtime); without it the runtime-global
        // default is toggled.
        let enabled = if let Some(thread_id) = params.thread_id.as_deref() {
            self.runtime
                .set_ultra_mode_for_thread(thread_id, params.enabled, params.trigger)
                .await
        } else {
            self.runtime
                .set_ultra_mode(params.enabled, params.trigger)
                .await
                .map_err(internal_error)?
                .ultra_mode
        };
        Ok(serde_json::to_value(ThreadSetUltraModeResult {
            enabled,
            thread_id: params.thread_id,
        })
        .unwrap())
    }

    async fn handle_thread_exit_plan(
        &self,
        params: ThreadExitPlanParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let resolved = self
            .runtime
            .resolve_pending_plan_exit(&params.request_id, params.approved)
            .await
            .map_err(internal_error)?;
        let mode = if let Some(pending) = &resolved {
            self.runtime
                .effective_policy_mode_for_thread(&pending.thread_id)
                .await
        } else {
            self.runtime.status().await.policy_mode
        };
        Ok(serde_json::to_value(ThreadExitPlanResult {
            resolved: resolved.is_some(),
            mode,
        })
        .unwrap())
    }

    async fn handle_thread_resolve_approval(
        &self,
        params: ThreadResolveApprovalParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let resolved = self
            .runtime
            .resolve_tool_approval(&params.approval_id, params.approved)
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(ThreadResolveApprovalResult { resolved }).unwrap())
    }

    async fn handle_thread_resolve_user_input(
        &self,
        params: ThreadResolveUserInputParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let resolved = self
            .runtime
            .resolve_user_input(&params.request_id, params.answers)
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(ThreadResolveUserInputResult { resolved }).unwrap())
    }
}

fn is_auto_selection(provider: Option<&str>, model: Option<&str>) -> bool {
    provider.is_some_and(|p| p.eq_ignore_ascii_case(roder_api::catalog::PROVIDER_AUTO))
        || model.is_some_and(|m| m.eq_ignore_ascii_case(roder_api::catalog::MODEL_AUTO))
}
