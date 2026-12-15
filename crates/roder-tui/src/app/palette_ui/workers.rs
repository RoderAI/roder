use super::*;
use crate::palette::{PaletteEntry, PaletteItem};
use crate::project_canvas::{Board, Status, Store};
use roder_protocol::Thread;
use std::collections::{HashMap, HashSet};

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) async fn open_project_dashboard(&mut self) {
        let entries = match self.worker_entries().await {
            Ok(entries) => entries,
            Err(error) => {
                self.record_error(format!("Project workers: {error}"));
                return;
            }
        };
        self.close_palette();
        self.show_provider_popup = false;
        self.native_models.picker = Some("workers");
        self.palette_source_filter = Some("workers".into());
        self.palette_query.clear();
        self.palette_entries = entries;
        self.palette_state
            .select(Some(usize::from(self.palette_entries.len() > 1)));
        self.show_palette = true;
    }

    async fn worker_entries(&mut self) -> anyhow::Result<Vec<PaletteEntry>> {
        let root = self
            .project
            .local_dir()
            .ok_or_else(|| anyhow::anyhow!("Open a local project to view workers"))?;
        let path = root.clone();
        let Some(board) = tokio::task::spawn_blocking(move || Store::worker_board(&path)).await??
        else {
            return Ok(vec![summary(
                "No Flash project board in this folder".into(),
            )]);
        };
        let cwd = root
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Invalid project path"))?;
        let threads = match threads_list(&self.client, Some(cwd)).await {
            Ok(threads) => threads,
            Err(err) => {
                self.record_error(format!("Worker threads unavailable: {err}"));
                vec![]
            }
        };
        Ok(rows(board, &threads))
    }
}

fn line(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(char::is_control, "")
}

fn entry(
    id: String,
    title: String,
    subtitle: Option<String>,
    action: PaletteAction,
) -> PaletteEntry {
    PaletteEntry {
        source_id: "workers".into(),
        source_label: if matches!(action, PaletteAction::SwitchThread(_)) {
            "open"
        } else {
            "info"
        }
        .into(),
        item: PaletteItem {
            id,
            title,
            subtitle,
            keywords: vec![],
            icon: None,
        },
        action,
    }
}

fn summary(title: String) -> PaletteEntry {
    entry(
        "summary".into(),
        title.clone(),
        None,
        PaletteAction::WorkerDetails(title),
    )
}

fn status(thread: &Thread) -> &'static str {
    if thread
        .status
        .active_flags
        .iter()
        .any(|flag| matches!(flag.as_str(), "userInputRequired" | "approvalRequired"))
    {
        "Needs input"
    } else if thread.status.active_turn_id.is_some() {
        "Running"
    } else {
        "Idle"
    }
}

fn rows(mut board: Board, threads: &[Thread]) -> Vec<PaletteEntry> {
    // A checkout controls the database. Only offer jumps to IDs independently
    // returned by thread/list for this project.
    let local: HashMap<_, _> = threads.iter().map(|t| (t.id.as_str(), t)).collect();
    board.issues.sort_by_key(|i| match i.status {
        Status::Blocked => 0,
        Status::Doing => 1,
        Status::Todo => 2,
        Status::Done => 3,
    });
    let linked: HashSet<_> = board
        .issues
        .iter()
        .filter_map(|i| i.thread.as_deref())
        .collect();
    let mut workers = linked.clone();
    workers.extend(board.tracked.iter().map(String::as_str));
    let running = workers
        .iter()
        .filter_map(|id| local.get(id))
        .filter(|t| status(t) == "Running")
        .count();
    let blocked = board
        .issues
        .iter()
        .filter(|i| i.status == Status::Blocked)
        .count();
    let mut result = vec![summary(format!(
        "{} workers | {running} active | {blocked} blocked | reviews {}/{} today | persistent {}",
        workers.len(),
        board.reviews_used,
        board.review_limit,
        if board.persistent { "on" } else { "off" }
    ))];
    let checkpoints: HashMap<_, _> = board.checkpoints.iter().map(|c| (c.issue, c)).collect();
    for issue in &board.issues {
        let thread = issue
            .thread
            .as_deref()
            .and_then(|id| local.get(id).copied());
        let worker = match (thread, issue.thread.as_ref()) {
            (Some(t), _) => status(t),
            (None, Some(_)) => "Unavailable",
            _ => "Unassigned",
        };
        let title = format!(
            "#{:<3} {:?} | {worker} | {}",
            issue.id,
            issue.status,
            line(&issue.title)
        );
        let subtitle = if let Some(check) = checkpoints.get(&issue.id) {
            format!("checkpoint r{} | {} reviews", check.revision, check.attempt)
        } else {
            line(&issue.detail)
        };
        let action = match thread {
            Some(t) => PaletteAction::SwitchThread(t.id.clone()),
            None => PaletteAction::WorkerDetails(format!("{title}: {}", line(&issue.detail))),
        };
        let mut row = entry(format!("issue:{}", issue.id), title, Some(subtitle), action);
        row.item.keywords.push(issue.detail.clone());
        if let Some(id) = &issue.thread {
            row.item.keywords.push(id.clone());
        }
        result.push(row);
    }
    for id in board.tracked {
        if linked.contains(id.as_str()) {
            continue;
        }
        let Some(thread) = local.get(id.as_str()) else {
            let title = format!("Unavailable | {}", line(&id));
            result.push(entry(
                id,
                title.clone(),
                None,
                PaletteAction::WorkerDetails(title),
            ));
            continue;
        };
        let name = thread.name.as_deref().unwrap_or(&thread.preview);
        result.push(entry(
            id.clone(),
            format!("{} | {}", status(thread), line(name)),
            None,
            PaletteAction::SwitchThread(id),
        ));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        rpc::{create_single_root_workspace, thread_request},
        state::ProjectRoot,
        tests::{test_app, test_thread_with_items},
    };
    use crate::project_canvas::Issue;

    #[tokio::test]
    async fn empty_dashboard_does_not_create_a_project() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.project = ProjectRoot::Local(dir.path().display().to_string());
        app.open_project_dashboard().await;
        assert!(app.show_palette);
        assert!(
            app.palette_matches()[0]
                .entry
                .item
                .title
                .contains("No Flash project")
        );
        assert!(!dir.path().join(".roder").exists());
    }

    #[test]
    fn dashboard_uses_flash_issues_and_only_links_visible_threads() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let store = Store::open(root.path())?;
        store.set_review_limit(6)?;
        for (id, status) in [("other", Status::Blocked), ("worker", Status::Doing)] {
            store.issue(&Issue {
                id: 0,
                revision: 0,
                title: "Test\nissue".into(),
                detail: "details".into(),
                status,
                thread: Some(id.into()),
                updated: 0,
            })?;
            store.track(id, "project_create")?;
        }
        store.track("solo", "project_send")?;
        let mut worker = test_thread_with_items("worker", vec![]);
        worker.status.active_turn_id = Some("turn".into());
        let mut solo = test_thread_with_items("solo", vec![]);
        solo.status.active_flags.push("approvalRequired".into());
        let board = Store::worker_board(root.path())?.unwrap();
        let entries = rows(board, &[worker, solo]);
        assert_eq!(entries.len(), 4);
        assert!(
            entries[0]
                .item
                .title
                .contains("3 workers | 1 active | 1 blocked | reviews 0/6")
        );
        assert!(matches!(entries[1].action, PaletteAction::WorkerDetails(_)));
        assert!(entries[2].item.title.contains("Running | Test issue"));
        assert!(
            entries[2]
                .item
                .subtitle
                .as_ref()
                .unwrap()
                .contains("checkpoint r1")
        );
        assert_eq!(
            entries[2].action,
            PaletteAction::SwitchThread("worker".into())
        );
        assert!(entries[3].item.title.contains("Needs input"));
        Ok(())
    }

    #[tokio::test]
    async fn enter_on_filtered_worker_resumes_its_thread() -> anyhow::Result<()> {
        use roder_app_server::{AppServer, AppServerFeatureConfig, LocalAppClient};
        use roder_core::{Runtime, fake_provider::FakeInferenceEngine};
        use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
        use std::sync::Arc;

        let dir = tempfile::tempdir()?;
        let mut builder = roder_api::extension::ExtensionRegistryBuilder::new();
        builder.inference_engine(Arc::new(FakeInferenceEngine));
        builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
            base_path: dir.path().join("threads"),
        }));
        let runtime = Runtime::new(builder.build()?, Default::default())?;
        let config = AppServerFeatureConfig::default()
            .with_workspace_registry_path(dir.path().join("workspaces.json"));
        let server = Arc::new(AppServer::with_feature_config(Arc::new(runtime), config));
        let mut app =
            crate::app::tests::test_app_with_client(LocalAppClient::new(server.clone()), server);
        let cwd = dir.path().canonicalize()?.display().to_string();
        let (workspace, root) = create_single_root_workspace(&app.client, &cwd).await?;
        let start: roder_protocol::ThreadStartResult = thread_request(
            &app.client,
            "thread/start",
            serde_json::json!({"workspaceId": workspace, "rootId": root, "model": "mock", "modelProvider": "mock"}),
        ).await?;
        let id = start.thread.id;
        let _: serde_json::Value = thread_request(
            &app.client,
            "thread/rename",
            serde_json::json!({"threadId": id, "name": "Integration checks"}),
        )
        .await?;
        app.project = ProjectRoot::Local(cwd);
        app.open_project_dashboard().await;
        Store::open(dir.path())?.track(&id, "project_create")?;
        app.handle_palette_key(
            crossterm::event::KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL),
            None,
        )
        .await;
        app.paste_palette_query("integration");
        assert_eq!(app.palette_matches().len(), 1);
        app.handle_palette_key(
            crossterm::event::KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            None,
        )
        .await;
        assert!(!app.show_palette);
        assert_eq!(app.thread_id, id);
        Ok(())
    }
}
