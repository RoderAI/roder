use anyhow::ensure;
use roder_protocol::{
    ThreadBranchParams, ThreadBranchPointsParams, ThreadBranchPointsResult, ThreadBranchResult,
    ThreadSessionEntriesParams, ThreadSessionEntriesResult,
};
use serde_json::Value;

use super::{AgentBackendBridge, Command};

impl AgentBackendBridge {
    pub(super) async fn session_entries(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadSessionEntriesParams = serde_json::from_value(params)?;
        let limit = params.limit.unwrap_or(100);
        ensure!(
            (1..=200).contains(&limit),
            "session entry limit must be between 1 and 200"
        );
        ensure!(
            params
                .cursor
                .as_ref()
                .is_none_or(|cursor| !cursor.is_empty()),
            "session entry cursor must not be empty"
        );
        let page = self
            .command(&params.thread_id, |reply| {
                Command::SessionEntries(params.cursor, limit, reply)
            })
            .await?;
        Ok(serde_json::to_value(ThreadSessionEntriesResult {
            thread_id: params.thread_id,
            page,
        })?)
    }

    pub(super) async fn branch_points(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadBranchPointsParams = serde_json::from_value(params)?;
        let points = self
            .command(&params.thread_id, Command::BranchPoints)
            .await?;
        Ok(serde_json::to_value(ThreadBranchPointsResult { points })?)
    }

    pub(super) async fn branch_backend(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadBranchParams = serde_json::from_value(params)?;
        let _lifecycle = self.terminal_lifecycle.lock().await;
        let source = self.threads.read().await.get(&params.thread_id).cloned();
        let (workspace_id, root_id) = if let Some(source) = source {
            ensure!(
                !source.ephemeral,
                "an ephemeral backend session cannot be branched"
            );
            let source = source.thread.read().await;
            ensure!(
                source.status.active_turn_id.is_none()
                    && !source
                        .turns
                        .iter()
                        .flatten()
                        .any(|turn| turn.status == "inProgress"),
                "wait for the active turn before branching"
            );
            (
                source.workspace_id.clone().unwrap_or_default(),
                source.root_id.clone().unwrap_or_default(),
            )
        } else {
            (String::new(), String::new())
        };
        let cwd = std::env::current_dir()?;
        let branch = self
            .backend
            .branch_thread(
                cwd.clone(),
                &params.thread_id,
                params.from_turn_id.as_deref(),
                self.runtime.status().await.policy_mode,
            )
            .await?;
        let id = branch.session.thread_id();
        ensure!(
            id != params.thread_id && !self.threads.read().await.contains_key(id),
            "branch must have a distinct thread ID"
        );
        let (thread, _) = self
            .register_session(
                branch.session,
                cwd,
                workspace_id,
                root_id,
                Some(params.thread_id),
                false,
            )
            .await;
        Ok(serde_json::to_value(ThreadBranchResult {
            thread,
            prompt: branch.prompt,
            images: branch.images,
        })?)
    }
}
