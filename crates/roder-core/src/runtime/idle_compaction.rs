use super::*;
use std::time::Duration;
use tokio::time::Instant;

const LEAD: Duration = Duration::from_secs(60);
const MIN_IDLE: Duration = Duration::from_secs(30);

pub(super) fn above_idle_threshold(
    cfg: &RuntimeConfig,
    provider: &str,
    model: &str,
    tokens: u32,
) -> bool {
    roder_api::catalog::effective_model_context_window(provider, model, cfg.model_context_window)
        .is_some_and(|window| u64::from(tokens) * 100 > u64::from(window) * 35)
}

impl Runtime {
    pub(crate) async fn cancel_idle_compaction(&self, thread_id: &ThreadId) {
        self.idle_compactions.lock().await.remove(thread_id);
    }

    pub(super) async fn schedule_idle_compaction(
        self: &Arc<Self>,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        provider: String,
        model: String,
        transcript: Vec<TranscriptItem>,
        expires: Instant,
    ) {
        let wake = (expires - LEAD).max(Instant::now() + MIN_IDLE);
        if wake >= expires || self.thread_store.is_none() {
            return;
        }
        let (cancel, mut cancelled) = oneshot::channel();
        self.idle_compactions
            .lock()
            .await
            .insert(thread_id.clone(), cancel);
        let runtime = Arc::downgrade(self);
        let thread_id = thread_id.clone();
        let turn_id = turn_id.clone();
        tokio::spawn(async move {
            tokio::select! {
                biased;
                _ = &mut cancelled => return,
                _ = tokio::time::sleep_until(wake) => {}
            }
            let Some(runtime) = runtime.upgrade() else {
                return;
            };
            // Recheck cancellation under the same admission lock used by turn
            // start, manual compaction, and unload, including time spent queued.
            let _guard = runtime.thread_admission(&thread_id).await;
            if cancelled.try_recv() != Err(oneshot::error::TryRecvError::Empty) {
                return;
            }
            runtime.cancel_idle_compaction(&thread_id).await;
            if Instant::now() >= expires
                || !runtime.accepting_turns.load(Ordering::Acquire)
                || runtime.ensure_execution_authority().is_err()
                || runtime
                    .thread_activity(&thread_id)
                    .await
                    .active_turn_id
                    .is_some()
            {
                return;
            }
            let result = runtime
                .compact_transcript_if_needed(
                    &thread_id,
                    &turn_id,
                    &provider,
                    &model,
                    transcript,
                    crate::compaction::CompactionOptions {
                        force: true,
                        completed: true,
                        allow_repeat: true,
                        cache_expiry: Some(expires),
                        ..Default::default()
                    },
                )
                .await;
            if let Err(error) = result {
                warn_stderr!("idle compaction failed for thread {thread_id}: {error}");
            }
        });
    }

    pub(crate) async fn summarize_cached_transcript(
        &self,
        context: &crate::compaction_summary::CompactionSummaryContext<'_>,
        transcript: &[TranscriptItem],
        expires: Instant,
    ) -> anyhow::Result<String> {
        let crate::compaction_summary::CompactionSummaryContext {
            thread_id,
            turn_id,
            provider,
            model,
            ..
        } = *context;
        let mut request = self
            .compaction_request_template(thread_id, turn_id, provider, model)
            .await?;
        let images = self.tool_images(provider, model);
        request.transcript = crate::tool_result_images::request_transcript(transcript, images);
        request.transcript.push(TranscriptItem::UserMessage(UserMessage::text(
            "Summarize the preceding conversation so work can resume. Preserve the user's goal, constraints, decisions, file references, results, and open tasks. Return only the summary. Do not call tools."
        )));
        request.runtime.auto_compact_token_limit = None;
        if let Some(policy) = &mut request.runtime.reliability {
            policy.provider_retry_max_attempts = 1;
        }
        let engine = self.engine_for(provider)?;
        anyhow::ensure!(Instant::now() < expires, "prompt cache window elapsed");
        let mut stream = engine
            .stream_turn(
                InferenceTurnContext {
                    thread_id,
                    turn_id,
                    tool_executor: None,
                },
                request,
            )
            .await?;
        let mut summary = String::new();
        let mut usage = None;
        while let Some(event) = stream.next().await {
            match event? {
                InferenceEvent::MessageDelta(delta) => summary.push_str(&delta.text),
                InferenceEvent::Usage(value) => usage = Some(value),
                InferenceEvent::Completed(_) => {
                    if let Some(usage) = usage {
                        self.record_thread_usage_metadata(thread_id, &usage).await?;
                        self.record_goal_token_usage(
                            thread_id,
                            turn_id,
                            i64::from(usage.total_tokens),
                        )
                        .await?;
                    }
                    anyhow::ensure!(
                        crate::compaction::accept_llm_compaction_summary(
                            transcript, &summary, images
                        ),
                        "summary did not reduce context"
                    );
                    return Ok(summary);
                }
                InferenceEvent::Failed(failure) => anyhow::bail!("{}", failure.message),
                InferenceEvent::ToolCallCompleted(_) => {
                    anyhow::bail!("idle summary requested a tool")
                }
                _ => {}
            }
        }
        anyhow::bail!("idle summary ended without completion")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_uses_effective_window_and_excludes_exactly_35_percent() {
        let cfg = RuntimeConfig {
            model_context_window: Some(200_000),
            ..Default::default()
        };
        assert!(!above_idle_threshold(&cfg, "openai", "gpt-6.2-sol", 70_000));
        assert!(above_idle_threshold(&cfg, "openai", "gpt-6.2-sol", 70_001));
        assert!(!above_idle_threshold(
            &cfg,
            "unknown",
            "gpt-6.2-sol",
            u32::MAX
        ));
    }
}
