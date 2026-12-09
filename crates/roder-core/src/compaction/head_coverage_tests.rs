//! Local LLM compaction must send every pre-suffix item to the summarizer.
use std::sync::{Arc, Mutex};

use roder_api::catalog::PROVIDER_MOCK;
use roder_api::extension::{ExtensionRegistryBuilder, InferenceEngineId};
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceTurnContext, ModelDescriptor,
};
use roder_api::transcript::TranscriptItem;
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;

use super::CompactionOptions;
use super::tests::tagged_history;
use crate::fake_provider::FakeInferenceEngine;
use crate::runtime::{Runtime, RuntimeConfig};

/// Wraps the fake engine and records the local summarizer prompts.
#[derive(Default)]
struct RecordingSummarizer {
    summary_prompts: Mutex<Vec<String>>,
    /// Reject summary prompts longer than this, as a provider prompt limit.
    max_prompt_chars: Option<usize>,
}

#[async_trait::async_trait]
impl InferenceEngine for RecordingSummarizer {
    fn id(&self) -> InferenceEngineId {
        FakeInferenceEngine.id()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        FakeInferenceEngine.capabilities()
    }

    async fn list_models(
        &self,
        context: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        FakeInferenceEngine.list_models(context).await
    }

    async fn stream_turn(
        &self,
        context: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        if request.metadata.get("roderCompactionSummary") == Some(&serde_json::json!(true))
            && let Some(TranscriptItem::UserMessage(prompt)) = request.transcript.first()
        {
            self.summary_prompts
                .lock()
                .unwrap()
                .push(prompt.text.clone());
            if self
                .max_prompt_chars
                .is_some_and(|limit| prompt.text.len() > limit)
            {
                anyhow::bail!("This model's maximum prompt length is exceeded by the request");
            }
        }
        FakeInferenceEngine.stream_turn(context, request).await
    }
}

#[tokio::test]
async fn local_llm_compaction_summarizes_the_whole_head() {
    let engine = Arc::new(RecordingSummarizer::default());
    let (compacted, prompts) = compact_with(engine).await;
    let (_, tags) = tagged_history();
    let draft = prompts
        .first()
        .expect("local compaction should ask the model for a summary");
    let missing: Vec<_> = tags
        .iter()
        .filter(|tag| *tag != "TAG-ACTIVE" && !draft.contains(tag.as_str()))
        .collect();
    assert!(missing.is_empty(), "summarizer never saw: {missing:?}");
    assert!(!draft.contains("TAG-ACTIVE"));

    assert_eq!(compacted.len(), 2);
    assert!(matches!(
        &compacted[0],
        TranscriptItem::ContextCompaction(record)
            if record.summary.contains("fake compaction summary")
    ));
    assert!(matches!(
        &compacted[1],
        TranscriptItem::UserMessage(message) if message.text.contains("TAG-ACTIVE")
    ));
}

/// When the summary request is too large, the retry shrinks the middle of
/// the head and still shows the summarizer the original task.
#[tokio::test]
async fn oversized_summary_retry_keeps_the_original_task() {
    let (items, _) = tagged_history();
    let full = super::summary_input_len(&items);
    let engine = Arc::new(RecordingSummarizer {
        max_prompt_chars: Some(full * 3 / 4),
        ..RecordingSummarizer::default()
    });
    let (compacted, prompts) = compact_with(engine).await;
    // The first prompt is rejected; the second is the fitted retry (a
    // verify prompt may follow).
    assert!(
        prompts.len() >= 2,
        "expected a retry, got {}",
        prompts.len()
    );
    assert!(prompts[0].len() > full * 3 / 4);
    let retry = &prompts[1];
    assert!(retry.len() <= full * 3 / 4 + 4_096, "{}", retry.len());
    assert!(
        retry.contains("TAG-USER-0"),
        "the original task was dropped"
    );
    assert!(retry.contains("Left out of the history below to fit this request:"));
    assert!(matches!(
        &compacted[0],
        TranscriptItem::ContextCompaction(record)
            if record.summary.contains("fake compaction summary")
    ));
}

async fn compact_with(engine: Arc<RecordingSummarizer>) -> (Vec<TranscriptItem>, Vec<String>) {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine.clone());
    let thread_root =
        std::env::temp_dir().join(format!("roder-head-coverage-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            default_provider: PROVIDER_MOCK.to_string(),
            default_model: "mock".to_string(),
            auto_compact_token_limit: Some(1),
            file_backed_dynamic_context: false,
            ..RuntimeConfig::default()
        },
    )
    .unwrap();
    let thread_id = runtime
        .create_thread(Some("Head coverage".to_string()))
        .await
        .unwrap()
        .thread_id;
    let (items, _) = tagged_history();

    let compacted = runtime
        .compact_transcript_if_needed(
            &thread_id,
            &"turn".to_string(),
            PROVIDER_MOCK,
            "mock",
            items,
            CompactionOptions {
                allow_repeat: true,
                force: true,
                ..CompactionOptions::default()
            },
        )
        .await
        .unwrap();
    let prompts = engine.summary_prompts.lock().unwrap().clone();
    let _ = std::fs::remove_dir_all(thread_root);
    (compacted, prompts)
}
