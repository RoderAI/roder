//! Wake threads whose automations are due, even with every window closed.
use super::queue::Queue;
use anyhow::{Context, Result};
use roder_automations::{AutomationStore, StoredAutomation, thread};
use roder_protocol::ThreadReadResult;
use serde_json::json;
use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};
use time::OffsetDateTime;

const TICK: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(60);

pub(super) async fn run(queue: &Queue, store: Option<&Path>, project: &Path) {
    let Some(store) = store else {
        return std::future::pending().await;
    };
    let mut retries = HashMap::new();
    loop {
        if let Err(error) = tick(queue, store, project, &mut retries).await {
            eprintln!("Could not read automations: {error:#}");
            tokio::time::sleep(RETRY).await;
        }
        tokio::time::sleep(TICK).await;
    }
}

async fn tick(
    queue: &Queue,
    store: &Path,
    project: &Path,
    retries: &mut HashMap<String, Instant>,
) -> Result<()> {
    // Nothing to do until a thread registers its first automation.
    if !store.is_file() {
        return Ok(());
    }
    let project = project.display().to_string();
    let due = thread::due(
        &AutomationStore::open(store)?,
        &project,
        OffsetDateTime::now_utc(),
    )?;
    for stored in due {
        let id = &stored.definition.id;
        if retries.get(id).is_some_and(|until| *until > Instant::now()) {
            continue;
        }
        if let Err(error) = wake(queue, store, &stored).await {
            eprintln!("Automation {id} could not start; retrying: {error:#}");
            retries.insert(id.clone(), Instant::now() + RETRY);
        } else {
            retries.remove(id);
        }
    }
    Ok(())
}

/// Start one run, or leave it due while the thread is busy.
async fn wake(queue: &Queue, store: &Path, stored: &StoredAutomation) -> Result<()> {
    let definition = &stored.definition;
    let id = definition.thread_id.as_deref().context("Missing thread")?;
    let read = queue
        .rpc("thread/read", json!({"threadId":id,"includeTurns":false}))
        .await?;
    let status = serde_json::from_value::<ThreadReadResult>(read)?
        .thread
        .context("Thread unavailable")?
        .status;
    // A follow-up the user queued goes first.
    if status.active_turn_id.is_some() || status.kind != "idle" || queue.has_ready(id).await? {
        return Ok(());
    }
    let now = OffsetDateTime::now_utc();
    if !thread::claim(store, stored, now)? {
        return Ok(());
    }
    let prompt = format!("Automation: {}\n\n{}", definition.name, definition.prompt);
    let started = queue
        .start(id, prompt, thread::run_context(definition, now))
        .await;
    if let Err(error) = started {
        // The run was never admitted, so keep it due.
        if let Some(last) = stored.last_checked_at {
            AutomationStore::open(store)?.update_last_checked(&definition.id, last)?;
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_daemon::queue::tests::server;
    use roder_api::{
        policy_mode::PolicyMode,
        tools::{ToolCall, ToolExecutionContext, ToolExecutor},
    };
    use roder_automations::thread::ThreadAutomations;
    use serde_json::Value;

    async fn turns(queue: &Queue, thread: &str) -> Result<Vec<Value>> {
        let params = json!({"threadId":thread,"includeTurns":true});
        let read = queue.rpc("thread/read", params).await?;
        Ok(read["thread"]["turns"]
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    async fn register(store: &Path, project: &Path, thread: &str) -> Result<()> {
        let tool = ThreadAutomations {
            store_path: store.into(),
            project: project.into(),
        };
        let arguments =
            json!({"mode":"create","name":"CI","prompt":"Check the build","intervalSeconds":3600});
        let call = ToolCall {
            id: "call".into(),
            name: thread::TOOL.into(),
            raw_arguments: arguments.to_string(),
            arguments,
            thread_id: thread.into(),
            turn_id: "turn".into(),
        };
        let ctx = ToolExecutionContext::new(thread, "turn", PolicyMode::Bypass);
        let result = tool.execute(ctx, call).await?;
        anyhow::ensure!(!result.is_error, "{}", result.text);
        Ok(())
    }

    /// Pretend the automations were created two hours ago.
    fn age(store: &Path) -> Result<()> {
        let store = AutomationStore::open(store)?;
        for mut stored in store.list_automations()? {
            let start = OffsetDateTime::now_utc().replace_nanosecond(0)? - time::Duration::hours(2);
            stored.definition.created_at = start;
            store.upsert_automation(&stored.definition, Some(start))?;
        }
        Ok(())
    }

    #[tokio::test]
    async fn cold_daemon_wakes_the_same_thread_once_per_slot() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let store = root.join("automations.sqlite3");
        let db = root.join("queue.sqlite3");
        let queue = Queue::open(server(Some(&root))?, &db)?;
        let workspace = queue
            .rpc(
                "workspace/create",
                json!({"roots":[{"path":root}],"defaultRootPath":root}),
            )
            .await?;
        let start = queue
            .rpc(
                "thread/start",
                json!({"workspaceId":workspace["workspace"]["id"],"model":"mock"}),
            )
            .await?;
        let id = start["thread"]["id"].as_str().unwrap();
        register(&store, &root, id).await?;
        let mut retries = HashMap::new();
        tick(&queue, &store, &root, &mut retries).await?;
        assert!(turns(&queue, id).await?.is_empty());
        age(&store)?;
        drop(queue);

        // A new daemon has never seen this thread or its last turn's settings.
        let queue = Queue::open(server(Some(&root))?, &db)?;
        for _ in 0..3 {
            tick(&queue, &store, &root, &mut retries).await?;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(retries.is_empty());
        let turns = turns(&queue, id).await?;
        assert_eq!(turns.len(), 1, "{turns:?}");
        let text = turns[0].to_string();
        assert!(
            text.contains(r"Automation: CI\n\nCheck the build"),
            "{text}"
        );
        // An open window can show what started the turn.
        let turn = &turns[0]["id"];
        let receipt = queue
            .request(json!({"action":"delivered","threadId":id,"turnId":turn}))
            .await?;
        assert_eq!(receipt[0], "Automation: CI\n\nCheck the build");
        assert!(!text.contains("automation_id"), "{text}");

        // A run that could not start stays due.
        register(&store, &root, "missing").await?;
        age(&store)?;
        tick(&queue, &store, &root, &mut retries).await?;
        assert_eq!(retries.len(), 1);
        let store = AutomationStore::open(&store)?;
        let project = root.display().to_string();
        let due = thread::due(&store, &project, OffsetDateTime::now_utc())?;
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].definition.thread_id.as_deref(), Some("missing"));
        Ok(())
    }
}
