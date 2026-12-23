//! Side chats: temporary threads that answer questions about a conversation
//! while its own turn keeps running.

use std::time::Duration;

use anyhow::Context;
use roder_api::events::ThreadId;
use roder_api::thread::ThreadMetadata;
use time::OffsetDateTime;

use super::history::{assign_events, seed_events_for_child};
use crate::Runtime;

/// Tools that only read, so a side chat cannot collide with the main turn's edits.
const SIDE_TOOLS: &[&str] = &["read_file", "list_files", "grep", "glob", "web_search"];

const SIDE_INSTRUCTIONS: &str = "This is a side chat about the conversation above. The user is \
asking you directly, while the main thread may still be working on its latest request. Answer \
only what is asked here, briefly. Do not continue the main thread's work or claim to have done \
it. You can read files and search, but not change anything. Tool output from the main thread is \
not included, so check the files when the answer depends on it. Nothing said here reaches the \
main thread.";

const END_TIMEOUT: Duration = Duration::from_secs(20);

/// Read-only tools the parent may use. An empty allowlist would mean every tool.
fn side_tools(parent: &[String]) -> Vec<String> {
    let mut tools = SIDE_TOOLS
        .iter()
        .filter(|tool| crate::runtime::allowlist_permits(parent, tool))
        .map(|tool| (*tool).to_owned())
        .collect::<Vec<_>>();
    if tools.is_empty() {
        tools.push("no-tools".to_owned());
    }
    tools
}

impl Runtime {
    /// Copies the conversation so far into a hidden, read-only thread. The
    /// parent may be running: only its saved messages are read, and nothing is
    /// written back.
    pub async fn start_side_thread(&self, parent_id: &ThreadId) -> anyhow::Result<ThreadMetadata> {
        roder_api::thread::validate_saved_thread_id(parent_id)?;
        let store = self.thread_store.as_ref().context("no thread store")?;
        let parent = store
            .load_thread(parent_id)
            .await?
            .context("thread not found")?;
        let metadata = parent.metadata.context("missing parent metadata")?;
        anyhow::ensure!(
            metadata.runner_binding.is_none()
                && metadata.runner_destination.is_none()
                && metadata.runner_state.is_none(),
            "side chats are not available on a thread bound to a remote runner"
        );
        let child_id = uuid::Uuid::new_v4().to_string();
        let mut events = seed_events_for_child(&parent.events, None)?;
        assign_events(&mut events, &child_id)?;
        let now = OffsetDateTime::now_utc();
        let developer_instructions = metadata
            .developer_instructions
            .as_deref()
            .into_iter()
            .chain([SIDE_INSTRUCTIONS])
            .collect::<Vec<_>>()
            .join("\n\n");
        let child = ThreadMetadata {
            thread_id: child_id.clone(),
            title: Some(format!(
                "{} (side chat)",
                metadata.title.as_deref().unwrap_or("Untitled thread")
            )),
            tool_allowlist: side_tools(&metadata.tool_allowlist),
            developer_instructions: Some(developer_instructions),
            // The host answers these for the main thread only.
            external_tools: Vec::new(),
            parent_thread_id: Some(parent_id.clone()),
            forked_from_turn_id: None,
            workspace_fork: None,
            created_at: now,
            updated_at: now,
            message_count: 0,
            usage: None,
            ..metadata
        };
        let policy = self.effective_policy_mode_for_thread(parent_id).await;
        self.side_threads.write().await.insert(child_id.clone());
        let seed = async {
            self.seed_child_thread(store, child.clone(), &child_id, events)
                .await?;
            self.set_thread_policy_mode(&child_id, policy).await
        }
        .await;
        if let Err(error) = seed {
            let _ = store.archive_thread(&child_id).await;
            self.side_threads.write().await.remove(&child_id);
            return Err(error);
        }
        // No `ThreadCreated`: listeners would offer it as a conversation.
        Ok(child)
    }

    /// Stops a side chat and removes it. Only accepts ids from
    /// [`Self::start_side_thread`], so it can never delete a real conversation.
    pub async fn end_side_thread(&self, id: &ThreadId) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.side_threads.read().await.contains(id),
            "not an open side chat"
        );
        let deadline = tokio::time::Instant::now() + END_TIMEOUT;
        loop {
            // A turn can still be admitted between these two calls.
            if let Some(turn) = self.active_turn_for_thread(id).await {
                self.interrupt_turn(id.clone(), turn).await?;
            }
            match self.idle_thread_admission(id).await {
                Ok(admission) => {
                    drop(admission);
                    break;
                }
                Err(error) if tokio::time::Instant::now() >= deadline => return Err(error),
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
        // Stores without deletion can still archive.
        if self.delete_thread(id).await.is_err() {
            self.archive_thread(id).await?;
        }
        self.side_threads.write().await.remove(id);
        Ok(())
    }

    pub(crate) async fn hide_side_threads(&self, threads: &mut Vec<ThreadMetadata>) {
        let side = self.side_threads.read().await;
        threads.retain(|thread| !side.contains(&thread.thread_id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restricted_parent_never_gains_tools() {
        assert_eq!(side_tools(&[]), SIDE_TOOLS);
        assert_eq!(
            side_tools(&["grep".into(), "shell".into()]),
            ["grep".to_owned()]
        );
        let none = side_tools(&["shell".into()]);
        assert!(!none.is_empty(), "empty would allow every tool");
        assert!(!crate::runtime::allowlist_permits(&none, "shell"));
        assert!(!crate::runtime::allowlist_permits(&none, "read_file"));
    }
}
