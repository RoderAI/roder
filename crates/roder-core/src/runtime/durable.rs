//! Opt-in trusted worker boundary. The durable store, not `active_turns`,
//! owns the turn. The caller must bind the lease to the correct tenant/thread
//! and serialize against interactive turns or reconfiguration of that thread.
use anyhow::{Result, ensure};
use roder_durable::{Effect, Event};

use super::*;
use crate::tool_execution::RuntimeTurnToolExecutor;
use crate::workspace_tools::native_tool_uses_remote_workspace;

impl Runtime {
    /// Resolve the persisted destination without starting a session before
    /// policy approval. Hosts must also pin their trusted runner provider.
    pub async fn durable_runner_binding(
        &self,
        thread_id: &ThreadId,
    ) -> Result<ThreadRunnerBinding> {
        ensure!(
            !self.allows_local_workspaces(),
            "durable tools require local workspaces to be disabled"
        );
        let binding = self
            .runner_binding_for_thread(thread_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("durable tools require a runner-bound thread"))?;
        ensure!(
            binding.destination.provider_id != "unix-local",
            "durable tools require a remote runner"
        );
        ensure!(
            self.remote_runner_provider_by_id(&binding.destination.provider_id)
                .is_some(),
            "runner provider is not installed"
        );
        Ok(binding)
    }

    /// Prepare a text turn for `roder_durable::Store::start`. Use trusted
    /// thread history, not local skill discovery or host workspace retrieval.
    /// The host can further restrict tools before persisting the request.
    pub async fn prepare_durable_turn(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: String,
    ) -> Result<AgentInferenceRequest> {
        ensure!(!input.trim().is_empty(), "empty durable turn input");
        let cfg = self.status().await;
        let provider = &cfg.default_provider;
        let model = &cfg.default_model;
        let capabilities = self.engine_for(provider)?.capabilities();
        let overrides = self.thread_turn_overrides(thread_id).await?;
        let profile = model_profile_for_provider_model(&cfg, provider, model);
        let mut instructions = instructions::round_instructions(
            crate::default_instructions(),
            &overrides,
            None,
            cfg.runtime_profile,
            profile.as_ref(),
        );
        let mode = self.effective_policy_mode_for_thread(thread_id).await;
        if mode == PolicyMode::Plan {
            instructions = apply_plan_mode(instructions);
        }
        instructions = self
            .goals
            .apply_goal_instructions(thread_id, instructions, mode)
            .await?;

        let mut transcript = self.prior_transcript(thread_id, turn_id).await?;
        ensure!(
            capabilities.image_input || !transcript_has_images(&transcript),
            "provider does not support image history"
        );
        transcript.push(TranscriptItem::UserMessage(UserMessage::text(input)));
        let mut tools = Vec::new();
        if capabilities.tool_calls
            && !self.allows_local_workspaces()
            && self.runner_binding_for_thread(thread_id).await?.is_some()
        {
            self.durable_runner_binding(thread_id).await?;
            tools = self.filtered_tool_specs(
                &cfg,
                model,
                provider,
                profile.as_ref(),
                &overrides.tool_allowlist,
                &[],
            );
            tools.retain(|tool| durable_tool_allowed(&overrides, &tool.name));
        }
        Ok(AgentInferenceRequest {
            model: ModelSelection::roder(provider, model),
            instructions,
            transcript,
            tool_choice: if tools.is_empty() {
                ToolChoice::None
            } else {
                ToolChoice::Auto
            },
            tools,
            reasoning: reasoning_for_model(&cfg, provider, model),
            output: OutputConfig::default(),
            runtime: RuntimeHints {
                profile: cfg.runtime_profile,
                hosted_web_search: HostedWebSearchConfig::disabled(),
                parallel_tool_calls: Some(false),
                tool_search: ToolSearchConfig::explicit(),
                ..Default::default()
            },
            metadata: serde_json::json!({}),
        })
    }

    /// Dispatch one claimed effect outside the checkpoint transaction. Never
    /// give the stream an executor: tools must pass through their own lease.
    /// An error does not guarantee the provider or runner performed no work.
    pub async fn execute_durable_effect(
        self: &Arc<Self>,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        effect: Effect,
    ) -> Result<Event> {
        let _permit = self
            .execution_lease
            .as_ref()
            .map(|lease| lease.enter())
            .transpose()?;
        let cfg = self.status().await;
        let engine = self.engine_for(&cfg.default_provider)?;
        let workspace = match &effect {
            Effect::Infer(request) => {
                ensure!(
                    request.model == ModelSelection::roder(cfg.default_provider, cfg.default_model),
                    "durable model differs from worker configuration"
                );
                None
            }
            Effect::Tool(call) => {
                let binding = self.durable_runner_binding(thread_id).await?;
                let overrides = self.thread_turn_overrides(thread_id).await?;
                ensure!(
                    durable_tool_allowed(&overrides, &call.name),
                    "durable turn requires a native remote workspace tool"
                );
                Some(binding.workspace.to_string_lossy().into_owned())
            }
        };
        let tools = RuntimeTurnToolExecutor {
            runtime: Arc::clone(self),
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            workspace,
            deadline: None,
        };
        let context = InferenceTurnContext {
            thread_id,
            turn_id,
            tool_executor: None,
        };
        effect.execute(engine.as_ref(), context, &tools).await
    }
}

fn durable_tool_allowed(overrides: &ThreadTurnOverrides, name: &str) -> bool {
    native_tool_uses_remote_workspace(name)
        && !overrides
            .external_tools
            .iter()
            .any(|tool| tool.name == name)
}

#[cfg(test)]
mod tests {
    use roder_durable::{Outcome, Store};

    use super::*;

    #[tokio::test]
    async fn responses_replay_contains_one_call_and_one_result() -> Result<()> {
        use roder_api::tools::ToolSpec;
        use roder_ext_openai_responses::OpenAiResponsesEngine;
        use serde_json::json;

        let mut request = Runtime::fake()?
            .prepare_durable_turn(&"thread".into(), &"turn".into(), "Read a file".into())
            .await?;
        request.tools = vec![ToolSpec {
            name: "read_file".into(),
            description: "Read".into(),
            parameters: json!({"type":"object","properties":{}}),
        }];
        request.tool_choice = ToolChoice::Auto;
        let mut db = Store::open(":memory:")?;
        db.start("run", request)?;
        let item = json!({"type":"function_call","id":"fc_1","call_id":"call_1",
            "name":"read_file","arguments":"{}","status":"completed"});
        let job = db.claim(30)?.unwrap();
        db.complete(
            &job.lease,
            serde_json::from_value(json!({"inference":[
                {"ToolCallCompleted":{"id":"call_1","name":"read_file","arguments":"{}"}},
                {"OutputItemCompleted":item},
                {"ProviderMetadata":{"output":[item]}},
                {"Completed":{"stop_reason":"completed"}}
            ]}))?,
        )?;
        let job = db.claim(30)?.unwrap();
        db.complete(
            &job.lease,
            Event::Tool {
                id: "call_1".into(),
                result: "contents".into(),
                is_error: false,
            },
        )?;
        let Effect::Infer(next) = db.claim(30)?.unwrap().effect else {
            panic!("expected inference")
        };
        let mapped = OpenAiResponsesEngine::map_request(&next);
        let input = mapped["input"].as_array().unwrap();
        for kind in ["function_call", "function_call_output"] {
            assert_eq!(
                input
                    .iter()
                    .filter(|v| v["type"] == kind && v["call_id"] == "call_1")
                    .count(),
                1
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn resumes_prepared_turn_on_fresh_runtime() -> Result<()> {
        let thread = "thread".to_owned();
        let turn = "turn".to_owned();
        let request = Runtime::fake()?
            .prepare_durable_turn(&thread, &turn, "Hello".into())
            .await?;
        assert!(request.tools.is_empty());
        assert_eq!(request.tool_choice, ToolChoice::None);
        assert_eq!(
            request.transcript,
            vec![TranscriptItem::UserMessage(UserMessage::text("Hello"))]
        );
        let mut store = Store::open(":memory:")?;
        store.start(&turn, request)?;
        let job = store.claim(30)?.unwrap();
        let event = Arc::new(Runtime::fake()?)
            .execute_durable_effect(&thread, &turn, job.effect)
            .await?;
        store.complete(&job.lease, event)?;
        assert!(matches!(
            store.status(&turn)?.state.outcome,
            Some(Outcome::Completed { text, .. }) if !text.is_empty()
        ));
        Ok(())
    }

    #[tokio::test]
    async fn rejects_model_drift_and_unbound_tools() -> Result<()> {
        let runtime = Arc::new(Runtime::fake()?);
        let thread = "thread".to_owned();
        let turn = "turn".to_owned();
        let mut request = runtime
            .prepare_durable_turn(&thread, &turn, "Hello".into())
            .await?;
        request.model.model = "different".into();
        let error = runtime
            .execute_durable_effect(&thread, &turn, Effect::Infer(Box::new(request)))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("model differs"));
        for local in [true, false] {
            runtime.set_allow_local_workspaces(local);
            let call = ToolCallCompleted {
                id: "id".into(),
                name: "list_files".into(),
                arguments: "{}".into(),
            };
            let error = runtime
                .execute_durable_effect(&thread, &turn, Effect::Tool(call))
                .await
                .unwrap_err();
            assert!(error.to_string().contains(if local {
                "local workspaces"
            } else {
                "runner-bound"
            }));
        }
        Ok(())
    }
}
