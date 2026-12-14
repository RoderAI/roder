use super::*;

impl Runtime {
    /// Serialize changes with turn admission. Active work includes approvals,
    /// provider cleanup and turns persisted by a previous server instance.
    pub(crate) async fn idle_thread_admission(
        &self,
        id: &ThreadId,
    ) -> anyhow::Result<tokio::sync::OwnedMutexGuard<()>> {
        roder_api::thread::validate_saved_thread_id(id)?;
        let admission = self.thread_admission(id).await;
        if let Some(store) = &self.thread_store {
            store
                .validate_thread_mutation(id, roder_api::thread::ThreadMutation::SavedConversation)
                .await?;
        }
        anyhow::ensure!(
            self.thread_activity(id).await.active_turn_id.is_none()
                && !self
                    .turn_lifecycle_snapshot(id)
                    .await?
                    .records
                    .iter()
                    .any(|record| record.state.requires_recovery()
                        || record.ownership == TurnCleanupOwnership::ProviderCleanupPending),
            "thread is still running or awaiting cleanup"
        );
        Ok(admission)
    }

    async fn edit_saved_thread(
        &self,
        id: &ThreadId,
        edit: impl FnOnce(&mut ThreadMetadata) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let store = self.thread_store.as_ref().context("no thread store")?;
        let mut metadata = store
            .load_thread_metadata(id)
            .await?
            .context("thread not found")?;
        anyhow::ensure!(&metadata.thread_id == id, "mismatched thread metadata");
        edit(&mut metadata)?;
        self.cancel_idle_compaction(id).await;
        store.update_thread_metadata(metadata.clone()).await?;
        let saved = store
            .load_thread_metadata(id)
            .await?
            .context("thread not found")?;
        anyhow::ensure!(
            saved.title == metadata.title
                && saved.workspace == metadata.workspace
                && saved.workspace_id == metadata.workspace_id
                && saved.root_id == metadata.root_id,
            "thread store did not persist the change"
        );
        Ok(())
    }

    pub async fn rename_thread(&self, id: &ThreadId, name: &str) -> anyhow::Result<()> {
        let name = name.trim();
        anyhow::ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "expected a non-empty, single-line thread name"
        );
        let _admission = self.idle_thread_admission(id).await?;
        self.edit_saved_thread(id, |metadata| {
            metadata.title = Some(name.to_owned());
            Ok(())
        })
        .await
    }

    pub async fn move_thread(
        &self,
        id: &ThreadId,
        workspace: String,
        workspace_id: String,
        root_id: String,
    ) -> anyhow::Result<()> {
        validate_thread_workspace(&workspace)?;
        let _admission = self.idle_thread_admission(id).await?;
        let _goal_guard = self.goals.idle_goal_guard(id).await?;
        anyhow::ensure!(
            self.list_thread_event_subscriptions(id).await.is_empty(),
            "cancel thread subscriptions before moving the thread"
        );
        self.edit_saved_thread(id, |metadata| {
            anyhow::ensure!(
                metadata.workspace_fork.is_none()
                    && metadata.runner_binding.is_none()
                    && metadata.runner_destination.is_none()
                    && metadata.runner_state.is_none(),
                "threads bound to a worktree or remote runner cannot be moved"
            );
            metadata.workspace = workspace;
            metadata.workspace_id = Some(workspace_id);
            metadata.root_id = Some(root_id);
            Ok(())
        })
        .await?;
        self.thread_events.remove_thread(id).await;
        self.goals.forget_thread(id).await;
        Ok(())
    }

    pub async fn archive_thread(&self, thread_id: &str) -> anyhow::Result<bool> {
        let id = thread_id.to_owned();
        let archived = self.retire_thread(&id, false).await?;
        if archived {
            let workspace = self.config.read().await.workspace.clone();
            crate::hooks::run_lifecycle(
                self,
                &id,
                &SESSION_HOOK_TURN_ID.to_string(),
                workspace.as_deref(),
                "SessionEnd",
                Some("clear"),
                serde_json::json!({"reason": "archive"}),
            )
            .await;
        }
        Ok(archived)
    }

    pub async fn delete_thread(&self, id: &ThreadId) -> anyhow::Result<bool> {
        self.retire_thread(id, true).await
    }

    async fn retire_thread(&self, id: &ThreadId, delete: bool) -> anyhow::Result<bool> {
        let _admission = self.idle_thread_admission(id).await?;
        let Some(store) = &self.thread_store else {
            return Ok(false);
        };
        let _goal_guard = self.goals.idle_goal_guard(id).await?;
        self.cancel_idle_compaction(id).await;
        let removed = if delete {
            store.delete_thread(id).await?
        } else {
            store.archive_thread(id).await?
        };
        if removed {
            self.goals.forget_thread(id).await;
            self.thread_events.remove_thread(id).await;
            self.thread_item_cache.lock().await.remove_thread(id);
            self.thread_policy_modes.write().await.remove(id);
            self.evict_runner_session(id).await;
        }
        Ok(removed)
    }
}
