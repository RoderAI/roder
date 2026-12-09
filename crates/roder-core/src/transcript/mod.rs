#[cfg(test)]
mod compaction_replay_tests;
#[cfg(test)]
mod compaction_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod turn_order_tests;

use roder_api::context::{ContextBlock, ContextBlockKind, ContextPlan, ContextQuery};
use roder_api::events::*;
use roder_api::retrieval::{RetrievalRoutePlan, RetrievalRoutePlanned};
use roder_api::transcript::{TranscriptItem, UserMessage};
use time::OffsetDateTime;

use crate::compaction::{
    estimate_prompt_tokens, estimate_text_tokens, item_text_len, trim_to_last_compaction_boundary,
};
use crate::runtime::{Runtime, StartTurnRequest};
use crate::tool_result_images::ToolImages;

/// Where a context block lands in the turn request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockPlacement {
    /// Same on every turn of a thread; sent before prior history.
    StableHead,
    /// Recomputed from each prompt; sent after prior history, right before the
    /// current user message. Persisted as tagged turn items so later turns
    /// replay them in place and the request stays an append-only extension.
    BeforePrompt,
}

/// Skill bodies are injected only for the turn that invokes them.
const SKILL_BODY_BLOCK_PREFIX: &str = "skills.body.";

fn block_placement(block: &ContextBlock) -> Option<BlockPlacement> {
    match block.kind {
        ContextBlockKind::RepositoryFact | ContextBlockKind::PriorSummary => {
            Some(BlockPlacement::StableHead)
        }
        ContextBlockKind::Instruction if block.id.starts_with(SKILL_BODY_BLOCK_PREFIX) => {
            Some(BlockPlacement::BeforePrompt)
        }
        ContextBlockKind::Instruction => Some(BlockPlacement::StableHead),
        ContextBlockKind::EntrypointHint
        | ContextBlockKind::Memory
        | ContextBlockKind::Knowledge
        | ContextBlockKind::RetrievedDocument => Some(BlockPlacement::BeforePrompt),
        ContextBlockKind::Environment
        | ContextBlockKind::ToolAvailability
        | ContextBlockKind::SafetyPolicy
        | ContextBlockKind::TaskMetadata
        | ContextBlockKind::RetrievalHint
        | ContextBlockKind::Other(_) => None,
    }
}

/// The window a turn starts with.
pub(crate) struct TurnTranscript {
    pub items: Vec<TranscriptItem>,
    /// How many leading items are the stable context head, which is rebuilt
    /// for every turn rather than read from history.
    pub stable_head_len: usize,
}

impl Runtime {
    pub(crate) async fn transcript_for_turn(
        &self,
        req: &StartTurnRequest,
        turn_id: &TurnId,
    ) -> anyhow::Result<TurnTranscript> {
        let context_plan = self.start_context_assembly(req, turn_id).await?;
        let mut head = Vec::new();
        let mut turn_blocks = Vec::new();
        for block in context_plan.blocks {
            match block_placement(&block) {
                Some(BlockPlacement::StableHead) => {
                    head.push(TranscriptItem::UserMessage(UserMessage::text(block.text)));
                }
                Some(BlockPlacement::BeforePrompt) => {
                    turn_blocks.push(TranscriptItem::UserMessage(UserMessage::context_block(
                        block.text, block.id, block.kind,
                    )));
                }
                None => {}
            }
        }
        // Layout: [stable head] + [prior turns] + [this turn's blocks] + [prompt].
        // Prompt-dependent blocks sit after history and are persisted with the
        // turn, so the next turn's request extends this one byte for byte.
        let stable_head_len = head.len();
        let mut transcript = head;
        transcript.extend(self.prior_transcript(&req.thread_id, turn_id).await?);
        for block in &turn_blocks {
            self.persist_turn_item(&req.thread_id, turn_id, block)
                .await?;
        }
        transcript.extend(turn_blocks);
        transcript.push(TranscriptItem::UserMessage(UserMessage::with_images(
            req.message.clone(),
            req.images.clone(),
        )));
        // Provider-specific compaction runs after routing selects the engine.
        Ok(TurnTranscript {
            items: transcript,
            stable_head_len,
        })
    }

    async fn start_context_assembly(
        &self,
        req: &StartTurnRequest,
        turn_id: &TurnId,
    ) -> anyhow::Result<ContextPlan> {
        self.emit(RoderEvent::ContextAssemblyStarted(ContextAssemblyStarted {
            thread_id: req.thread_id.clone(),
            turn_id: turn_id.clone(),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;

        let query = ContextQuery {
            thread_id: req.thread_id.clone(),
            turn_id: turn_id.clone(),
            prompt: req.message.clone(),
            workspace: Some(req.workspace.clone()),
            token_budget: None,
        };
        let mut blocks = self.skill_context_blocks(req, turn_id).await;
        for provider in &self.registry.context_providers {
            for block in provider.blocks(&query).await? {
                self.emit(RoderEvent::ContextBlockAdded(ContextBlockAdded {
                    thread_id: req.thread_id.clone(),
                    turn_id: turn_id.clone(),
                    block_type: format!("{:?}", block.kind),
                    byte_count: block.text.len() as u64,
                    estimated_tokens: estimate_text_tokens(&block.text),
                    priority: block.priority,
                    timestamp: OffsetDateTime::now_utc(),
                }))
                .await;
                blocks.push(block);
            }
        }
        let plan = if self.registry.context_planners.is_empty() {
            ContextPlan { blocks }
        } else {
            let mut plan = ContextPlan { blocks };
            for planner in &self.registry.context_planners {
                plan = planner.plan(&query, plan.blocks).await?;
            }
            plan
        };
        for block in plan
            .blocks
            .iter()
            .filter(|block| matches!(block.kind, ContextBlockKind::EntrypointHint))
        {
            self.emit(RoderEvent::ContextEntrypointCandidatesInjected(
                ContextEntrypointCandidatesInjected {
                    thread_id: req.thread_id.clone(),
                    turn_id: turn_id.clone(),
                    candidate_count: block
                        .metadata
                        .get("candidate_count")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0),
                    block_byte_count: block.text.len() as u64,
                    estimated_tokens: estimate_text_tokens(&block.text),
                    timestamp: OffsetDateTime::now_utc(),
                },
            ))
            .await;
        }
        for block in plan
            .blocks
            .iter()
            .filter(|block| matches!(block.kind, ContextBlockKind::RetrievalHint))
        {
            if let Some(value) = block.metadata.get("retrievalPlan")
                && let Ok(plan) = serde_json::from_value::<RetrievalRoutePlan>(value.clone())
            {
                self.emit(RoderEvent::RetrievalRoutePlanned(RetrievalRoutePlanned {
                    plan,
                }))
                .await;
            }
        }
        Ok(plan)
    }

    pub(crate) async fn complete_context_assembly(
        &self,
        req: &StartTurnRequest,
        turn_id: &TurnId,
        transcript: &[TranscriptItem],
        tool_images: ToolImages,
    ) {
        let block_count = transcript.len() as u64;
        let total_byte_count = transcript
            .iter()
            .map(item_text_len)
            .map(|len| len as u64)
            .sum::<u64>();
        let prompt_estimated_tokens = estimate_prompt_tokens(transcript, tool_images);
        self.emit(RoderEvent::ContextAssemblyCompleted(
            ContextAssemblyCompleted {
                thread_id: req.thread_id.clone(),
                turn_id: turn_id.clone(),
                block_count,
                total_byte_count,
                estimated_tokens: prompt_estimated_tokens,
                prompt_estimated_tokens,
                token_budget: None,
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;
    }

    async fn prior_transcript(
        &self,
        thread_id: &ThreadId,
        current_turn_id: &TurnId,
    ) -> anyhow::Result<Vec<TranscriptItem>> {
        let Some(store) = &self.thread_store else {
            return Ok(Vec::new());
        };
        let Some(snapshot) = store.load_thread(thread_id).await? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for turn in snapshot.turns {
            if &turn.turn_id == current_turn_id {
                continue;
            }
            let mut items = context_blocks_first(turn.items);
            crate::transcript_recovery::close_unanswered_calls(&mut items);
            out.extend(items);
        }
        Ok(trim_to_last_compaction_boundary(out))
    }
}

/// A turn persists its prompt at admission, before context assembly runs, so
/// its context blocks are stored after the prompt. Replay them ahead of it, in
/// the order the turn's requests sent them.
pub(crate) fn context_blocks_first(items: Vec<TranscriptItem>) -> Vec<TranscriptItem> {
    let (mut ordered, rest): (Vec<_>, Vec<_>) = items
        .into_iter()
        .partition(TranscriptItem::is_context_block);
    ordered.extend(rest);
    ordered
}
