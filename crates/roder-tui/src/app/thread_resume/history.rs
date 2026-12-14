use super::*;

fn completed(turn: &Turn, active: Option<&str>) -> bool {
    turn.status == "completed" && turn.error.is_none() && active != Some(turn.id.as_str())
}

fn completed_from_history(thread: &Thread) -> Option<&str> {
    thread.turns.as_deref()?.iter().rev().find_map(|turn| {
        completed(turn, thread.status.active_turn_id.as_deref()).then_some(turn.id.as_str())
    })
}

pub(super) fn last_completed_turn(
    thread: &Thread,
    lifecycle: &TurnLifecycleSnapshot,
) -> Option<String> {
    // The first history page can contain only the current, still-running turn.
    completed_from_history(thread)
        .or_else(|| {
            lifecycle
                .records
                .iter()
                .filter(|record| {
                    record.thread_id == thread.id
                        && record.state == TurnLifecycleState::Completed
                        && thread.status.active_turn_id.as_ref() != Some(&record.turn_id)
                })
                .max_by_key(|record| record.timestamp)
                .map(|record| record.turn_id.as_str())
        })
        .map(str::to_owned)
}

#[derive(Debug, Default)]
pub(in crate::app) struct SeenTurn {
    item_ids: HashSet<String>,
    saw_reply: bool,
}

#[derive(Debug, Clone)]
pub(in crate::app) struct ResumeItem {
    pub turn: Arc<str>,
    pub item: Item,
    pub completed_reply: Option<NativeCompletedReply>,
}

#[cfg(test)]
impl From<Item> for ResumeItem {
    fn from(item: Item) -> Self {
        Self {
            turn: Arc::from("test"),
            item,
            completed_reply: None,
        }
    }
}

pub(super) fn take_unseen_items(
    turns: Vec<Turn>,
    active: Option<&str>,
    seen: &mut HashMap<String, SeenTurn>,
) -> Vec<ResumeItem> {
    let mut items = Vec::new();
    for turn in turns {
        // Pages arrive newest first and can split a turn. Only its last
        // assistant item can be a reply, even if the next page has more.
        let success = completed(&turn, active);
        let turn_id = Arc::<str>::from(turn.id.as_str());
        let seen = seen.entry(turn.id).or_default();
        let last = turn.items.iter().rposition(
            |item| matches!(item, Item::AgentMessage { text, .. } if !text.trim().is_empty()),
        );
        let mark_reply = success && !seen.saw_reply;
        seen.saw_reply |= last.is_some();
        for (index, item) in turn.items.into_iter().enumerate() {
            if seen.item_ids.insert(resume_item_id(&item).to_owned()) {
                let completed_reply = (mark_reply
                    && last == Some(index)
                    && matches!(
                        &item,
                        Item::AgentMessage {
                            status: None | Some(ThreadItemStatus::Completed),
                            ..
                        }
                    ))
                .then(|| NativeCompletedReply {
                    saved_turn: Some(turn_id.clone()),
                    elapsed: turn
                        .duration_ms
                        .and_then(|ms| u64::try_from(ms).ok())
                        .map(Duration::from_millis),
                });
                items.push(ResumeItem {
                    turn: turn_id.clone(),
                    item,
                    completed_reply,
                });
            }
        }
    }
    items
}

pub(super) fn resume_item_id(item: &Item) -> &str {
    match item {
        Item::UserMessage { id, .. }
        | Item::AgentMessage { id, .. }
        | Item::Reasoning { id, .. }
        | Item::ToolExecution { id, .. }
        | Item::RoutingDecision { id, .. }
        | Item::Compaction { id, .. }
        | Item::Error { id, .. }
        | Item::Raw { id, .. } => id,
    }
}

pub(super) fn split_resume_items(
    items: Vec<ResumeItem>,
    use_compaction_boundary: bool,
) -> (Vec<ResumeItem>, Vec<ResumeItem>) {
    if items.len() <= RESUME_VISIBLE_TAIL_ITEMS {
        return (Vec::new(), items);
    }
    let latest_compaction_tail_start = items
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, item)| matches!(item.item, Item::Compaction { .. }).then_some(index + 1))
        // Pi writes the summary after the entries it keeps. The position of
        // the marker in the transcript is not a boundary for display.
        .filter(|start| use_compaction_boundary && items.len().saturating_sub(*start) <= RESUME_VISIBLE_TAIL_ITEMS);
    let start = latest_compaction_tail_start
        .unwrap_or_else(|| items.len().saturating_sub(RESUME_VISIBLE_TAIL_ITEMS));
    let mut older = items;
    let visible = older.split_off(start);
    (older, visible)
}

pub(in crate::app) fn reasoning_blocks_text(blocks: &[String]) -> String {
    blocks
        .iter()
        .filter(|block| !block.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub(in crate::app) fn routing_decision_summary(
    decision: &roder_protocol::InferenceRoutingDecisionEvent,
) -> String {
    let selected = format!(
        "{} / {}",
        decision.selected_selection.provider, decision.selected_selection.model
    );
    let verb = match format!("{:?}", decision.decision.outcome).as_str() {
        "Abstained" => "kept",
        "Fallback" => "fell back to",
        "Escalated" => "escalated to",
        _ => "selected",
    };
    let thinking = decision
        .decision
        .reasoning
        .as_ref()
        .map(|reasoning| {
            if !reasoning.enabled {
                "thinking off".to_string()
            } else {
                format!("thinking {}", reasoning.level.as_deref().unwrap_or("on"))
            }
        })
        .map(|label| format!(" ({label})"))
        .unwrap_or_default();
    format!("Auto {verb} {selected}{thinking}")
}

pub(in crate::app) struct ResumedThread {
    pub thread: Option<Thread>,
    pub lifecycle: TurnLifecycleSnapshot,
    pub before: Option<String>,
}

pub(in crate::app) async fn read_thread<C: AppClient>(
    client: &C,
    thread_id: &str,
) -> anyhow::Result<ResumedThread> {
    let response = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/resume")),
            method: "thread/resume".to_string(),
            params: Some(
                serde_json::to_value(ThreadResumeParams {
                    thread_id: thread_id.to_string(),
                    limit: Some(RESUME_VISIBLE_TAIL_ITEMS),
                    max_bytes: None,
                })
                .unwrap(),
            ),
        })
        .await;
    if response
        .error
        .as_ref()
        .is_some_and(|error| error.code == -32012 && error.message == "forbidden: missing_scope")
    {
        // A read-only session can still browse bounded history without opening
        // a runtime session or running resume hooks.
        let (page, read) = tokio::join!(
            request_history_page(client, thread_id, None),
            read_thread_snapshot(client, thread_id, false),
        );
        let mut page = decode_response::<ThreadHistoryReadResult>(page)?;
        let read = read?;
        page.thread = page.thread.or(read.thread);
        return resumed_thread(thread_id, page, read.lifecycle);
    }
    if response.error.as_ref().is_some_and(|error| {
        error.code == -32601
            || matches!(
                error.message.as_str(),
                "thread store does not support bounded history pagination"
                    | "thread history requires a thread store"
                    | "thread/resume is unsupported by this backend"
            )
    }) {
        let read = read_thread_snapshot(client, thread_id, true).await?;
        return Ok(ResumedThread {
            thread: read.thread,
            lifecycle: read.lifecycle,
            before: None,
        });
    }
    let ThreadResumeResult {
        history: mut page,
        lifecycle,
    } = decode_response(response)?;
    if page.thread.is_none() {
        // The thread may exist only in the current app-server instance.
        let read = read_thread_snapshot(client, thread_id, false).await?;
        page.thread = read.thread;
        return resumed_thread(thread_id, page, read.lifecycle);
    }
    resumed_thread(thread_id, page, lifecycle)
}

pub(super) fn resumed_thread(
    thread_id: &str,
    page: ThreadHistoryReadResult,
    lifecycle: TurnLifecycleSnapshot,
) -> anyhow::Result<ResumedThread> {
    anyhow::ensure!(
        page.thread
            .as_ref()
            .is_none_or(|thread| thread.id == thread_id),
        "history response references another thread"
    );
    Ok(ResumedThread {
        thread: page.thread,
        lifecycle,
        before: page_cursor(page.has_more, page.before)?,
    })
}

pub(super) async fn request_history_page<C: AppClient>(
    client: &C,
    thread_id: &str,
    before: Option<String>,
) -> roder_protocol::JsonRpcResponse {
    let limit = if before.is_some() {
        RESUME_OLDER_BATCH_ITEMS
    } else {
        RESUME_VISIBLE_TAIL_ITEMS
    };
    client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/history/read")),
            method: "thread/history/read".to_string(),
            params: Some(
                serde_json::to_value(ThreadHistoryReadParams {
                    thread_id: thread_id.to_string(),
                    before,
                    limit: Some(limit),
                    max_bytes: None,
                })
                .unwrap(),
            ),
        })
        .await
}

pub(super) fn page_cursor(
    has_more: bool,
    before: Option<String>,
) -> anyhow::Result<Option<String>> {
    if !has_more {
        return Ok(None);
    }
    let before = before
        .filter(|cursor| !cursor.is_empty())
        .ok_or_else(|| anyhow::anyhow!("history page is missing its next cursor"))?;
    Ok(Some(before))
}

pub(super) async fn read_thread_snapshot<C: AppClient>(
    client: &C,
    thread_id: &str,
    include_turns: bool,
) -> anyhow::Result<ThreadReadResult> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/read")),
            method: "thread/read".to_string(),
            params: Some(
                serde_json::to_value(ThreadReadParams {
                    thread_id: thread_id.to_string(),
                    include_turns,
                })
                .unwrap(),
            ),
        })
        .await;
    decode_response(res)
}

pub(super) fn lifecycle_recovery_warning(
    thread_id: &str,
    lifecycle: &TurnLifecycleSnapshot,
) -> Option<String> {
    let recovery_needed = lifecycle
        .records
        .iter()
        .filter(|record| record.state == TurnLifecycleState::RecoveryNeeded)
        .count();
    let corrupt_records = lifecycle.corrupt_record_count;

    let mut warnings = Vec::new();
    if recovery_needed > 0 {
        let turns = if recovery_needed == 1 {
            "turn was"
        } else {
            "turns were"
        };
        warnings.push(format!(
            "Recovery warning: {recovery_needed} {turns} reconciled after an interrupted runtime. Verify results before continuing."
        ));
    }
    if corrupt_records > 0 {
        let records = if corrupt_records == 1 {
            "record was"
        } else {
            "records were"
        };
        warnings.push(format!(
            "Lifecycle warning: {corrupt_records} corrupt lifecycle {records} skipped. Inspect with `roder thread lifecycle {thread_id} --json`."
        ));
    }

    (!warnings.is_empty()).then(|| warnings.join("\n"))
}

pub(super) fn title_from_thread(thread: &Thread) -> Option<String> {
    thread.turns.as_ref()?.iter().find_map(|turn| {
        turn.items.iter().find_map(|item| {
            if let Item::UserMessage { text, .. } = item {
                (!text.trim().is_empty()).then(|| truncate(text.trim(), 72))
            } else {
                None
            }
        })
    })
}

pub(super) fn message_count_from_thread(thread: &Thread) -> usize {
    if let Some(message_count) = thread.message_count {
        return message_count as usize;
    }
    thread
        .turns
        .as_deref()
        .unwrap_or_default()
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter(|item| matches!(item, Item::UserMessage { .. } | Item::AgentMessage { .. }))
        .count()
}

pub(super) fn thread_has_user_message(thread: &Thread) -> bool {
    thread
        .turns
        .as_deref()
        .unwrap_or_default()
        .iter()
        .flat_map(|turn| turn.items.iter())
        .any(|item| matches!(item, Item::UserMessage { text, .. } if !text.trim().is_empty()))
}
