use crate::runtime::Runtime;
use futures::StreamExt;
use roder_api::provider_error::{ProviderFailure, ProviderFailureKind};
use roder_api::{
    events::{ThreadId, TurnId},
    inference::*,
    transcript::TranscriptItem,
};
#[cfg(test)]
#[path = "provider_compaction_transaction_tests.rs"]
mod transaction_tests;

pub(crate) enum NativeCompactionOutcome {
    Unsupported,
    Compacted {
        window: Vec<TranscriptItem>,
        reduced_tool_count: u32,
    },
    Preempted(Vec<TranscriptItem>),
}

#[derive(Debug)]
struct CompactionPreempted;
impl std::fmt::Display for CompactionPreempted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("compaction preempted by new input")
    }
}
impl std::error::Error for CompactionPreempted {}

async fn preemptible<T>(
    future: impl std::future::Future<Output = anyhow::Result<T>>,
    steering: &mut Option<tokio::sync::watch::Receiver<u64>>,
) -> anyhow::Result<T> {
    if let Some(steering) = steering {
        tokio::select! { biased; _ = crate::runtime::sampling::wait_for_steer(steering) => Err(CompactionPreempted.into()), result = future => result }
    } else {
        future.await
    }
}

impl Runtime {
    pub(crate) async fn compact_with_provider(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        provider: &str,
        model: &str,
        transcript: &[TranscriptItem],
        options: &crate::compaction::CompactionOptions,
    ) -> anyhow::Result<NativeCompactionOutcome> {
        let engine = self.engine_for(provider)?;
        let cfg = self.status().await;
        let mut request = self
            .compaction_request_template(thread_id, turn_id, provider, model)
            .await?;
        request.model = ModelSelection::roder(provider, model);
        request.transcript = crate::tool_result_images::request_transcript(
            transcript,
            crate::tool_result_images::ToolImages::for_engine(engine.as_ref(), model),
        );
        request.runtime.auto_compact_token_limit = None;
        request.runtime.prompt_cache_key = Some(thread_id.clone());
        request.runtime.parallel_tool_calls = Some(true);
        request.runtime.reliability = Some(cfg.reliability.clone().into());
        if let Some(hint) = &options.preserve_hint {
            let developer = request.instructions.developer.get_or_insert_default();
            developer.push_str(&format!("\nCompaction must preserve: {hint}"));
        }
        let mut steering = self.compaction_steering(turn_id).await;
        let attempts = if options.cache_expiry.is_some() {
            1
        } else {
            cfg.reliability.provider_retry_max_attempts.max(1)
        };
        let mut spent = 0u32;
        let mut reduced_tool_count = 0;
        while spent < attempts {
            anyhow::ensure!(
                options
                    .cache_expiry
                    .is_none_or(|expires| tokio::time::Instant::now() < expires),
                "prompt cache window elapsed"
            );
            request
                .runtime
                .reliability
                .as_mut()
                .unwrap()
                .provider_retry_max_attempts = attempts - spent;
            let ctx = InferenceTurnContext {
                thread_id,
                turn_id,
                tool_executor: None,
            };
            let outcome: anyhow::Result<Option<Vec<TranscriptItem>>> = async {
                let Some(mut stream) =
                    preemptible(engine.compact_turn(ctx, request.clone()), &mut steering).await?
                else {
                    return Ok(None);
                };
                self.begin_compaction_usage(turn_id).await;
                let mut boundary = None;
                let mut completed = false;
                while let Some(event) =
                    preemptible(async { Ok(stream.next().await) }, &mut steering).await?
                {
                    match event? {
                        InferenceEvent::ProviderMetadata(metadata) => {
                            if metadata["kind"] == "reliability_retry_attempt" {
                                spent = spent.saturating_add(1);
                            }
                            if crate::compaction::provider_metadata_has_compaction(&metadata) {
                                let item = TranscriptItem::ProviderMetadata(metadata);
                                if boundary.as_ref().is_some_and(|prior| prior != &item) {
                                    return Err(ProviderFailure::new(
                                        ProviderFailureKind::Protocol,
                                        "native compaction emitted conflicting boundaries",
                                    )
                                    .into());
                                }
                                boundary = Some(item);
                            }
                        }
                        InferenceEvent::Usage(usage)
                            if !self
                                .record_compaction_usage(thread_id, turn_id, &usage)
                                .await? =>
                        {
                            self.record_thread_usage_metadata(thread_id, &usage).await?;
                            self.record_goal_token_usage(
                                thread_id,
                                turn_id,
                                usage.total_tokens as i64,
                            )
                            .await?;
                        }
                        InferenceEvent::Completed(_) => {
                            completed = true;
                            break;
                        }
                        InferenceEvent::Failed(failure) => {
                            return Err(ProviderFailure::new(
                                ProviderFailureKind::Protocol,
                                failure.message,
                            )
                            .into());
                        }
                        InferenceEvent::ToolCallCompleted(_) => {
                            return Err(ProviderFailure::new(
                                ProviderFailureKind::Protocol,
                                "native compaction emitted an executable tool call",
                            )
                            .into());
                        }
                        _ => {}
                    }
                }
                if !completed {
                    return Err(ProviderFailure::new(
                        ProviderFailureKind::StreamInterrupted,
                        "native compaction ended without terminal completion",
                    )
                    .into());
                }
                let boundary = boundary.ok_or_else(|| {
                    ProviderFailure::new(
                        ProviderFailureKind::Protocol,
                        "native compaction completed without durable boundary",
                    )
                })?;
                // The candidate is not a replay boundary until the entire attempt
                // validates. Failed attempts still bill usage, but retain history.
                self.persist_turn_item(thread_id, turn_id, &boundary)
                    .await?;
                Ok(Some(vec![boundary]))
            }
            .await;
            spent = spent.saturating_add(1);
            match outcome {
                Err(error) if error.is::<CompactionPreempted>() => {
                    return Ok(NativeCompactionOutcome::Preempted(transcript.to_vec()));
                }
                Err(error)
                    if spent < attempts
                        && error
                            .downcast_ref::<ProviderFailure>()
                            .is_some_and(|failure| {
                                failure.kind.is_retryable() && !failure.retry_budget_exhausted
                            }) =>
                {
                    let failure = error.downcast_ref::<ProviderFailure>().unwrap();
                    let policy: roder_api::reliability::ReliabilityRequestPolicy =
                        cfg.reliability.clone().into();
                    let deadline = tokio::time::Instant::now()
                        + std::time::Duration::from_millis(
                            roder_api::reliability::provider_retry_delay_ms(&policy, spent),
                        );
                    if preemptible(
                        async {
                            tokio::time::sleep_until(
                                failure
                                    .retry_not_before
                                    .map_or(deadline, |server| server.max(deadline)),
                            )
                            .await;
                            Ok(())
                        },
                        &mut steering,
                    )
                    .await
                    .is_err()
                    {
                        return Ok(NativeCompactionOutcome::Preempted(transcript.to_vec()));
                    }
                }
                Ok(Some(window)) => {
                    return Ok(NativeCompactionOutcome::Compacted {
                        window,
                        reduced_tool_count,
                    });
                }
                Ok(None) if engine.requires_native_compaction() => {
                    anyhow::bail!(
                        "provider {provider} requires native compaction but returned unsupported"
                    );
                }
                Ok(None) => return Ok(NativeCompactionOutcome::Unsupported),
                Err(error)
                    if engine.requires_native_compaction()
                        && options.cache_expiry.is_none()
                        && reduced_tool_count == 0
                        && crate::compaction::is_context_overflow_failure(&error) =>
                {
                    reduced_tool_count = crate::compaction::reduce_native_compaction_tool_outputs(
                        &mut request.transcript,
                    );
                    if reduced_tool_count == 0 {
                        return Err(error);
                    }
                    // One additional attempt with smaller input, without
                    // replenishing retries spent on transport failures.
                    spent = spent.saturating_sub(1);
                }
                Err(error)
                    if !engine.requires_native_compaction()
                        && crate::compaction::is_context_overflow_failure(&error) =>
                {
                    self.persist_turn_item(
                        thread_id,
                        turn_id,
                        &TranscriptItem::ProviderMetadata(serde_json::json!({
                        "kind":"compaction_fallback","reason":"native_window_does_not_fit"})),
                    )
                    .await?;
                    return Ok(NativeCompactionOutcome::Unsupported);
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::{
        extension::ExtensionRegistryBuilder, inference_routing::ModelSelectionMode,
        transcript::UserMessage,
    };
    use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    struct NativeEngine(Mutex<Vec<AgentInferenceRequest>>);
    #[async_trait::async_trait]
    impl InferenceEngine for NativeEngine {
        fn id(&self) -> String {
            "chosen".into()
        }
        fn capabilities(&self) -> InferenceCapabilities {
            InferenceCapabilities::text_only()
        }
        async fn list_models(
            &self,
            _: InferenceProviderContext<'_>,
        ) -> anyhow::Result<Vec<ModelDescriptor>> {
            Ok(vec![])
        }
        async fn stream_turn(
            &self,
            _: InferenceTurnContext<'_>,
            _: AgentInferenceRequest,
        ) -> anyhow::Result<InferenceEventStream> {
            panic!("text-summary fallback used instead of native compaction")
        }
        async fn compact_turn(
            &self,
            ctx: InferenceTurnContext<'_>,
            request: AgentInferenceRequest,
        ) -> anyhow::Result<Option<InferenceEventStream>> {
            assert_ne!(ctx.thread_id, "compaction-summary");
            assert_eq!(request.model.provider, "chosen");
            assert_eq!(request.model.model, "selected-model");
            assert!(
                request
                    .instructions
                    .developer
                    .as_deref()
                    .unwrap()
                    .contains("preserve the goal")
            );
            let mut requests = self.0.lock().unwrap();
            requests.push(request);
            let mut events = vec![Ok(InferenceEvent::ProviderMetadata(
                json!({"output":[{"type":"compaction","id":"native1","encrypted_content":"opaque"}],
                "compacted_input":[{"type":"message","role":"user","content":"retained goal"},{"type":"compaction","id":"native1","encrypted_content":"opaque"}]}),
            ))];
            if requests.len() == 1 {
                events.push(Err(ProviderFailure::new(
                    ProviderFailureKind::StreamInterrupted,
                    "fixture disconnect",
                )
                .into()));
            } else {
                assert!(
                    requests[1].transcript == requests[0].transcript,
                    "a retry must use the original uncommitted history"
                );
                events.push(Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("completed".into()),
                    provider_response_id: Some("native-response".into()),
                })));
            }
            Ok(Some(Box::pin(futures::stream::iter(events))))
        }
    }
    #[tokio::test]
    async fn manual_native_compaction_uses_thread_selection_and_retries_original_window() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Arc::new(NativeEngine(Mutex::new(vec![])));
        let mut registry = ExtensionRegistryBuilder::new();
        registry.inference_engine(engine.clone());
        registry.inference_engine(Arc::new(crate::fake_provider::FakeInferenceEngine));
        registry.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
            base_path: dir.path().into(),
        }));
        let mut config = crate::RuntimeConfig::default();
        config.reliability.provider_retry_initial_backoff_ms = 0;
        let runtime = Runtime::new(registry.build().unwrap(), config).unwrap();
        let thread = runtime.create_thread(None).await.unwrap().thread_id;
        runtime
            .set_thread_selection_mode(
                &thread,
                ModelSelectionMode::manual("chosen", "selected-model", None),
            )
            .await
            .unwrap();
        let turn = "compact-turn".to_string();
        runtime
            .persist_turn_item(
                &thread,
                &turn,
                &TranscriptItem::UserMessage(UserMessage::text("long history".repeat(1_000))),
            )
            .await
            .unwrap();
        let outcome = runtime
            .force_compact_thread(&thread, &turn, Some("preserve the goal".into()))
            .await
            .unwrap();
        assert!(outcome.compacted);
        assert_eq!(runtime.compaction_generation(&thread), 1);
        assert_eq!(
            runtime.compaction_hysteresis_baseline(&thread),
            Some(outcome.estimated_tokens_after)
        );
        let options = runtime.compaction_options_for_turn(&thread, true);
        let grown = vec![
            crate::compaction::build_compaction_record("previous boundary".into()),
            TranscriptItem::UserMessage(UserMessage::text("new context".repeat(10_000))),
        ];
        assert!(
            crate::compaction::compaction_skip_reason(
                &grown,
                None,
                Some(1),
                &options,
                crate::tool_result_images::ToolImages::Forwarded
            )
            .is_none(),
            "a prior turn boundary must permit compaction after context grows"
        );
        assert_eq!(
            runtime.compaction_generation(&thread),
            1,
            "reading options must not count as a new compaction"
        );
        assert_eq!(engine.0.lock().unwrap().len(), 2);
        let snapshot = runtime.load_thread(&thread).await.unwrap().unwrap();
        assert_eq!(
            snapshot
                .turns
                .iter()
                .flat_map(|turn| &turn.items)
                .filter(|item| crate::compaction::is_compaction_boundary(item))
                .count(),
            1,
            "only the completed retry may commit"
        );
    }
}
