//! Mutations run on the history worker's client, separately from the focused
//! composer. A replacement backend gets a fresh channel, never a queued action.
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, ensure};
use roder_protocol::{
    ThreadArchiveParams, ThreadArchiveResult, ThreadBranchParams, ThreadDeleteParams,
    ThreadDeleteResult, ThreadMoveParams, ThreadMoveResult, ThreadRenameParams,
    WorkspaceListParams, WorkspaceListResult,
};
use tokio::sync::{mpsc, oneshot};

use super::{NativeAutomationChange, NativeThread, NativeThreadRefresh, automations, summary};
use crate::app::{
    AppClient,
    forks::branch_thread,
    rpc::{create_single_root_workspace, thread_request},
    thread_rename::rename_thread,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeThreadAction {
    OpenProject,
    Rename(String),
    /// Copy the conversation in this project without creating a worktree.
    Fork,
    Archive,
    Delete,
    /// Apply to every automation on this thread.
    Automations(NativeAutomationChange),
    /// Absolute destination directory for a local project.
    Move(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeThreadOutcome {
    ProjectOpened(NativeThread),
    Renamed(String),
    Forked(NativeThread),
    Archived,
    Deleted,
    AutomationsUpdated,
    Moved,
}

pub(super) type Port = Arc<Mutex<Option<mpsc::Sender<Request>>>>;

pub(super) struct Request {
    backend: String,
    thread_id: String,
    action: NativeThreadAction,
    reply: oneshot::Sender<Result<NativeThreadOutcome, String>>,
}

impl NativeThreadRefresh {
    pub(super) fn attach_actions(&self) -> mpsc::Receiver<Request> {
        let (tx, rx) = mpsc::channel(8);
        *self.actions.lock().unwrap() = Some(tx);
        rx
    }

    /// Dispatch against this surface's attached backend. The caller retains
    /// control of which tab, if any, should be opened when the action succeeds.
    pub async fn perform(
        &self,
        backend: &str,
        thread_id: &str,
        action: NativeThreadAction,
    ) -> Result<NativeThreadOutcome, String> {
        let sender = self
            .actions
            .lock()
            .unwrap()
            .clone()
            .ok_or("Project is not connected")?;
        let (reply, result) = oneshot::channel();
        sender
            .send(Request {
                backend: backend.into(),
                thread_id: thread_id.into(),
                action,
                reply,
            })
            .await
            .map_err(|_| "Project is no longer connected")?;
        result
            .await
            .map_err(|_| "Project disconnected before the action was confirmed")?
    }
}

impl Request {
    pub(super) async fn run(self, client: &impl AppClient, backend: &str, root: Option<&Path>) {
        if self.reply.is_closed() {
            return;
        }
        let result = if self.action == NativeThreadAction::OpenProject {
            match root {
                Some(root) => super::project::open(client, root)
                    .await
                    .map(NativeThreadOutcome::ProjectOpened)
                    .map_err(|e| e.to_string()),
                None => Err("Open a local Roder session to manage this project".into()),
            }
        } else if self.backend == backend {
            execute(client, backend, self.thread_id, self.action)
                .await
                .map_err(|err| err.to_string())
        } else {
            Err(format!("This thread needs the {} backend", self.backend))
        };
        let _ = self.reply.send(result);
    }
}

async fn execute(
    client: &impl AppClient,
    backend: &str,
    thread_id: String,
    action: NativeThreadAction,
) -> anyhow::Result<NativeThreadOutcome> {
    ensure!(!thread_id.is_empty(), "Missing thread ID");
    match action {
        NativeThreadAction::OpenProject => anyhow::bail!("Project requires a local folder"),
        NativeThreadAction::Rename(name) => {
            let name = name.trim();
            ensure!(!name.is_empty(), "Enter a thread name");
            let params = ThreadRenameParams {
                thread_id: thread_id.clone(),
                name: name.into(),
            };
            let result = rename_thread(client, params).await?;
            ensure!(
                result.thread_id == thread_id,
                "Could not confirm the renamed thread"
            );
            Ok(NativeThreadOutcome::Renamed(result.name))
        }
        NativeThreadAction::Fork => {
            let params = ThreadBranchParams {
                thread_id: thread_id.clone(),
                from_turn_id: None,
            };
            let child = branch_thread(client, params).await?.thread;
            ensure!(
                !child.id.is_empty() && child.id != thread_id,
                "Could not confirm a new thread"
            );
            Ok(NativeThreadOutcome::Forked(summary(child, backend)))
        }
        NativeThreadAction::Archive => {
            let params = ThreadArchiveParams {
                thread_id: thread_id.clone(),
            };
            let result: ThreadArchiveResult =
                thread_request(client, "thread/archive", params).await?;
            ensure!(
                result.thread_id == thread_id && result.archived,
                "Could not archive this thread"
            );
            Ok(NativeThreadOutcome::Archived)
        }
        NativeThreadAction::Delete => {
            let params = ThreadDeleteParams {
                thread_id: thread_id.clone(),
            };
            let result: ThreadDeleteResult =
                thread_request(client, "thread/delete", params).await?;
            ensure!(
                result.thread_id == thread_id && result.deleted,
                "Could not delete this thread"
            );
            Ok(NativeThreadOutcome::Deleted)
        }
        NativeThreadAction::Automations(change) => {
            automations::change(client, &thread_id, change).await?;
            Ok(NativeThreadOutcome::AutomationsUpdated)
        }
        NativeThreadAction::Move(cwd) => {
            ensure!(
                Path::new(&cwd).is_absolute(),
                "Select an absolute project directory"
            );
            let path = tokio::fs::canonicalize(&cwd)
                .await
                .with_context(|| format!("Cannot open project directory {cwd}"))?;
            let cwd = path.to_str().context("Invalid project directory name")?;
            let (workspace_id, root_id) = move_destination(client, cwd).await?;
            let params = ThreadMoveParams {
                thread_id: thread_id.clone(),
                workspace_id,
                root_id: Some(root_id),
            };
            let result: ThreadMoveResult = thread_request(client, "thread/move", params).await?;
            ensure!(
                result.thread_id == thread_id && result.cwd == cwd,
                "Could not confirm the moved thread"
            );
            Ok(NativeThreadOutcome::Moved)
        }
    }
}

async fn move_destination(client: &impl AppClient, cwd: &str) -> anyhow::Result<(String, String)> {
    // workspace/create upserts existing entries, including their custom names.
    // Prefer a dedicated project when a folder is also part of a larger one.
    let listing: WorkspaceListResult =
        thread_request(client, "workspace/list", WorkspaceListParams {}).await?;
    if let Some((workspace, root)) = listing
        .workspaces
        .iter()
        .filter_map(|workspace| {
            let root = workspace.roots.iter().find(|root| root.path == cwd)?;
            Some((workspace, root))
        })
        .min_by_key(|(workspace, _)| workspace.roots.len())
    {
        return Ok((workspace.id.clone(), root.id.clone()));
    }
    create_single_root_workspace(client, cwd).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        NativeInput, NativeSurface,
        state::ProjectRoot,
        tests::{RecordingClient, test_app, test_app_with_client, test_thread_with_items},
    };
    use roder_app_server::{AppServer, AppServerFeatureConfig, LocalAppClient};
    use roder_core::Runtime;
    use roder_protocol::{JsonRpcError, ThreadBranchResult, WorkspaceCreateResult};

    fn local_client(home: &Path) -> LocalAppClient {
        let config = AppServerFeatureConfig::default()
            .with_workspace_registry_path(home.join("workspaces.json"));
        LocalAppClient::new(Arc::new(AppServer::with_feature_config(
            Arc::new(Runtime::fake().unwrap()),
            config,
        )))
    }

    #[tokio::test]
    async fn moving_to_an_existing_root_preserves_workspace_and_folder_names() {
        let home = tempfile::tempdir().unwrap();
        let client = local_client(home.path());
        let dest = home.path().canonicalize().unwrap();
        let cwd = dest.to_str().unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut roots = vec![
            serde_json::json!({"path": other.path()}),
            serde_json::json!({"path": cwd, "name": "Custom folder"}),
        ];
        // Initially the destination is a non-default root. When a standalone
        // workspace is added for the same folder, it should take precedence.
        for name in ["Multi-root project", "Dedicated project"] {
            let created: WorkspaceCreateResult = thread_request(
                &client,
                "workspace/create",
                serde_json::json!({"name": name, "roots": roots}),
            )
            .await
            .unwrap();
            let workspace = created.workspace;
            let (id, root_id) = move_destination(&client, cwd).await.unwrap();
            assert_eq!(id, workspace.id);
            assert_eq!(root_id, workspace.roots.last().unwrap().id);
            let listing: WorkspaceListResult =
                thread_request(&client, "workspace/list", WorkspaceListParams {})
                    .await
                    .unwrap();
            assert!(listing.workspaces.contains(&workspace));
            roots.remove(0);
        }
    }

    #[tokio::test]
    async fn moving_to_an_unregistered_folder_creates_a_workspace_for_that_folder() {
        let home = tempfile::tempdir().unwrap();
        let client = local_client(home.path());
        let dest = home.path().canonicalize().unwrap();
        let cwd = dest.to_str().unwrap();
        let (id, root_id) = move_destination(&client, cwd).await.unwrap();
        let listing: WorkspaceListResult =
            thread_request(&client, "workspace/list", WorkspaceListParams {})
                .await
                .unwrap();
        let workspace = listing.workspaces.iter().find(|w| w.id == id).unwrap();
        assert_eq!(workspace.default_root_id, root_id);
        assert_eq!(workspace.roots.len(), 1);
        assert_eq!(workspace.roots[0].path, cwd);
    }

    #[tokio::test]
    async fn inactive_thread_actions_leave_the_active_turn_and_draft_untouched() {
        let mut child = test_thread_with_items("child", vec![]);
        child.name = Some("Copied conversation".into());
        let mut client = RecordingClient::new();
        client.branch_result = Some(ThreadBranchResult {
            thread: child,
            prompt: None,
            images: vec![],
        });
        let server = Arc::new(AppServer::new(Arc::new(Runtime::fake().unwrap())));
        let mut app = test_app_with_client(client.clone(), server);
        app.project = ProjectRoot::Local("/project".into());
        app.composer.insert_str("Unrelated draft");
        app.active_turn_id = Some("running".into());
        let before = app.native_view_state();
        let (surface, _port) = NativeSurface::new();
        let (refresh, history) = surface.thread_history();
        let worker = surface.serve_thread_history(&app).unwrap();

        let rename = NativeThreadAction::Rename("  Inactive  ".into());
        assert_eq!(
            refresh
                .perform(&before.backend, "background", rename)
                .await
                .unwrap(),
            NativeThreadOutcome::Renamed("Inactive".into()),
        );
        let forked = refresh
            .perform(&before.backend, "background", NativeThreadAction::Fork)
            .await
            .unwrap();
        let NativeThreadOutcome::Forked(thread) = forked else {
            panic!("expected a fork")
        };
        assert_eq!(thread.id, "child");
        assert_eq!(thread.title, "Copied conversation");
        assert_eq!(thread.backend, before.backend);
        assert!(
            refresh
                .perform("other-backend", "background", NativeThreadAction::Delete)
                .await
                .is_err()
        );
        let after = app.native_view_state();
        assert_eq!(after.composer, before.composer);
        assert_eq!(after.active_turn, before.active_turn);
        assert_eq!(after.session_thread_id, before.session_thread_id);
        assert_eq!(after.title, before.title);
        drop(history);
        worker.await.unwrap();
        assert!(
            refresh
                .perform(&before.backend, "background", NativeThreadAction::Archive)
                .await
                .is_err()
        );

        let requests = client.requests.lock().unwrap();
        let mutations: Vec<_> = requests
            .iter()
            .filter(|req| req.method != "thread/list")
            .collect();
        assert_eq!(mutations.len(), 2);
        assert_eq!(mutations[0].method, "thread/rename");
        assert_eq!(mutations[1].method, "thread/branch");
        for request in mutations {
            assert_eq!(request.params.as_ref().unwrap()["threadId"], "background");
        }
    }

    #[tokio::test]
    async fn failed_or_invalid_actions_cannot_report_success() {
        let mut client = RecordingClient::new();
        client.response_error = Some(JsonRpcError {
            code: -32000,
            message: "Thread is running".into(),
            data: None,
        });
        for action in [
            NativeThreadAction::Archive,
            NativeThreadAction::Delete,
            NativeThreadAction::Move(std::env::temp_dir().display().to_string()),
        ] {
            let error = execute(&client, "roder", "saved".into(), action)
                .await
                .unwrap_err();
            assert!(error.to_string().contains("Thread is running"));
        }
        for action in [
            NativeThreadAction::Rename("  ".into()),
            NativeThreadAction::Move("relative".into()),
        ] {
            assert!(
                execute(&client, "roder", "saved".into(), action)
                    .await
                    .is_err()
            );
        }
        let requests = client.requests.lock().unwrap();
        let methods: Vec<_> = requests.iter().map(|r| r.method.as_str()).collect();
        assert_eq!(
            methods,
            ["thread/archive", "thread/delete", "workspace/list"]
        );
    }

    #[tokio::test]
    async fn rename_notification_matches_both_backend_and_session_id() {
        let mut app = test_app();
        let (mut surface, _port) = NativeSurface::new();
        app.composer.insert_str("Draft");
        let before = app.native_view_state();
        for (backend, thread) in [
            ("different", before.session_thread_id.as_str()),
            (before.backend.as_str(), "different"),
            (before.backend.as_str(), before.session_thread_id.as_str()),
        ] {
            assert_eq!(app.native_view_state().title, before.title);
            app.handle_native_command(
                NativeInput::ThreadRenamed {
                    backend: backend.into(),
                    thread: thread.into(),
                    title: "Updated".into(),
                },
                &mut surface,
            )
            .await;
        }
        assert_eq!(app.native_view_state().title, "Updated");
        assert_eq!(app.native_view_state().composer, before.composer);
    }
}
