//! Request layout across turns: stable context stays ahead of history and
//! prompt-dependent blocks sit right before the prompt and are persisted with
//! the turn, so each turn's request extends the previous one.

use std::sync::Arc;

use roder_api::context::{ContextBlock, ContextBlockKind, ContextProvider, ContextQuery};
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::transcript::{AssistantMessage, TranscriptItem, UserMessage};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;

use super::tests::{transcript_texts, turn_request};
use super::{BlockPlacement, block_placement};
use crate::fake_provider::FakeInferenceEngine;
use crate::runtime::{Runtime, RuntimeConfig};

pub(super) const WORKSPACE_RULES: &str = "stable workspace rules";
const REPO_FACT: &str = "repository fact";

/// Returns blocks in planner order (highest priority first), so the
/// prompt-dependent hint and skill body come before the stable blocks.
pub(super) struct PerTurnContext;

#[async_trait::async_trait]
impl ContextProvider for PerTurnContext {
    fn id(&self) -> String {
        "per-turn-context".to_string()
    }

    async fn blocks(&self, query: &ContextQuery) -> anyhow::Result<Vec<ContextBlock>> {
        Ok(vec![
            block(
                "entrypoints",
                ContextBlockKind::EntrypointHint,
                &format!("Likely entry points for: {}", query.prompt),
                90,
            ),
            block(
                "skills.body.review",
                ContextBlockKind::Instruction,
                &format!("<skill name=\"review\">for {}</skill>", query.prompt),
                90,
            ),
            block(
                "workspace.rules",
                ContextBlockKind::Instruction,
                WORKSPACE_RULES,
                80,
            ),
            block("repo", ContextBlockKind::RepositoryFact, REPO_FACT, 50),
            block(
                "memory",
                ContextBlockKind::Memory,
                &format!("memory for {}", query.prompt),
                40,
            ),
        ])
    }
}

fn block(id: &str, kind: ContextBlockKind, text: &str, priority: i32) -> ContextBlock {
    ContextBlock {
        id: id.to_string(),
        kind,
        text: text.to_string(),
        priority,
        token_estimate: None,
        metadata: serde_json::Value::Null,
    }
}

pub(super) fn first_difference(a: &[TranscriptItem], b: &[TranscriptItem]) -> usize {
    a.iter()
        .zip(b)
        .position(|(left, right)| left != right)
        .unwrap_or_else(|| a.len().min(b.len()))
}

#[test]
fn stable_blocks_lead_and_prompt_dependent_blocks_trail() {
    let placement = |id: &str, kind: ContextBlockKind| block_placement(&block(id, kind, "", 0));
    for (id, kind) in [
        ("skills.global_index", ContextBlockKind::Instruction),
        ("repo", ContextBlockKind::RepositoryFact),
        ("summary", ContextBlockKind::PriorSummary),
    ] {
        assert_eq!(placement(id, kind), Some(BlockPlacement::StableHead));
    }
    for (id, kind) in [
        ("skills.body.review", ContextBlockKind::Instruction),
        ("entrypoints", ContextBlockKind::EntrypointHint),
        ("memory", ContextBlockKind::Memory),
        ("knowledge", ContextBlockKind::Knowledge),
        ("code-index", ContextBlockKind::RetrievedDocument),
    ] {
        assert_eq!(placement(id, kind), Some(BlockPlacement::BeforePrompt));
    }
    for (id, kind) in [
        ("route", ContextBlockKind::RetrievalHint),
        ("tools", ContextBlockKind::ToolAvailability),
        ("env", ContextBlockKind::Environment),
    ] {
        assert_eq!(placement(id, kind), None);
    }
}

#[tokio::test]
async fn new_turn_keeps_prior_history_in_the_shared_prefix() {
    let root = std::env::temp_dir().join(format!("roder-turn-order-{}", uuid::Uuid::new_v4()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.context_provider(Arc::new(PerTurnContext));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: root.clone(),
    }));
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    // The runtime adds its built-in skill index ahead of provider blocks.
    let mut stable_head = None;

    // Each turn persists what the runtime persists, in its order: admission
    // saves the prompt, building the request then saves the turn's context
    // blocks (after the prompt), and the turn loop saves the model's reply. The
    // final request of a turn is the turn's transcript with its round items
    // appended.
    let mut final_requests = Vec::new();
    for (turn, prompt) in ["first task", "second task", "third task"]
        .into_iter()
        .enumerate()
    {
        let turn_id = format!("turn-{turn}");
        runtime
            .persist_turn_item(
                &thread_id,
                &turn_id,
                &TranscriptItem::UserMessage(UserMessage::text(prompt)),
            )
            .await
            .unwrap();
        let mut request = runtime
            .transcript_for_turn(&turn_request(&thread_id, prompt), &turn_id)
            .await
            .unwrap()
            .items;
        let texts = transcript_texts(&request);
        let head = *stable_head.get_or_insert(request.len() - 4);
        assert!(texts[0].starts_with("<skills "));
        assert_eq!(&texts[head - 2..head], [WORKSPACE_RULES, REPO_FACT]);
        assert_eq!(
            &texts[texts.len() - 4..],
            [
                format!("Likely entry points for: {prompt}").as_str(),
                format!("<skill name=\"review\">for {prompt}</skill>").as_str(),
                format!("memory for {prompt}").as_str(),
                prompt,
            ],
            "per-turn blocks keep planner order and sit right before the prompt"
        );

        let reply = TranscriptItem::AssistantMessage(AssistantMessage {
            text: format!("done with {prompt}"),
            phase: None,
        });
        runtime
            .persist_turn_item(&thread_id, &turn_id, &reply)
            .await
            .unwrap();
        request.push(reply);
        final_requests.push(request);
    }

    // Each turn persisted its blocks, so turn N's request starts with turn
    // N-1's whole final request: the cached prefix covers all prior history.
    for (previous_turn, pair) in final_requests.windows(2).enumerate() {
        assert_eq!(
            first_difference(&pair[0], &pair[1]),
            pair[0].len(),
            "turn {} extends the previous turn's request",
            previous_turn + 1
        );
        let hints = pair[1]
            .iter()
            .filter(|item| {
                matches!(item, TranscriptItem::UserMessage(message)
                    if message.is_context_block() && message.text.starts_with("Likely entry points"))
            })
            .count();
        assert_eq!(
            hints,
            previous_turn + 2,
            "earlier turns' hints replay in place"
        );
    }
    let _ = std::fs::remove_dir_all(root);
}
