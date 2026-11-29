use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use roder_api::backend::{BackendBranch, BackendHistoryItem, BackendStart};
use roder_api::policy_mode::PolicyMode;
use serde_json::{Value, json};

use crate::{rpc::Rpc, session::Session, storage};

pub(crate) async fn create(
    program: &Path,
    discovery_cwd: &Path,
    thread_id: &str,
    from_turn_id: Option<&str>,
    policy_mode: PolicyMode,
) -> anyhow::Result<BackendBranch> {
    ensure!(
        policy_mode == PolicyMode::Bypass,
        "select Bypass mode or use --yolo to branch a Pi session"
    );
    let source = storage::find(discovery_cwd, thread_id).await?;
    // Pi's fork acknowledgement returns the prompt text, not its images.
    let images = from_turn_id
        .and_then(|id| {
            source
                .summary
                .snapshot
                .turns
                .iter()
                .find(|turn| turn.id == id)
        })
        .and_then(|turn| {
            turn.items.iter().find_map(|item| match item {
                BackendHistoryItem::User { images, .. } => Some(images.clone()),
                _ => None,
            })
        })
        .unwrap_or_default();
    let cwd = PathBuf::from(&source.summary.snapshot.cwd);
    ensure!(
        cwd.is_absolute(),
        "Pi session has no absolute workspace path"
    );
    // The RPC operation changes the process's session ID. Use a separate
    // process so the original keeps its identity and can continue independently.
    let mut rpc = Rpc::spawn(
        program,
        &cwd,
        crate::rpc::Mode::Persistent,
        Some(&source.path),
    )?;
    let before = rpc.request(json!({"type":"get_state"})).await?;
    ensure!(
        before["sessionId"] == thread_id,
        "Pi did not reopen the source session"
    );
    let request = match from_turn_id {
        Some(id) => json!({"type":"fork","entryId":id}),
        None => json!({"type":"clone"}),
    };
    let result = rpc.request(request).await?;
    ensure!(
        result["cancelled"] != true,
        "a Pi extension cancelled branching"
    );
    let state = rpc.request(json!({"type":"get_state"})).await?;
    let id = state["sessionId"]
        .as_str()
        .filter(|id| !id.is_empty() && *id != thread_id)
        .context("Pi did not create a new session")?;
    let saved = if state["messageCount"] == 0 {
        // Pi lazily creates a file for a fork before the first user message.
        None
    } else {
        let path = state["sessionFile"]
            .as_str()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .context("Pi did not report an absolute branch file path")?;
        Some(
            storage::read_created_branch(path, id.into())
                .await?
                .summary
                .snapshot,
        )
    };
    let start = BackendStart {
        cwd,
        model: None,
        resume_thread: Some(id.into()),
        policy_mode,
    };
    Ok(BackendBranch {
        session: Box::new(Session::from_state(rpc, start, saved, &state)?),
        images,
        prompt: result
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}
