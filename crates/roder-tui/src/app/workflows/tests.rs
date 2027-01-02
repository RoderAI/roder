use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{Terminal, backend::TestBackend};
use roder_api::{
    dynamic_workflows::{
        WorkflowAgentRun, WorkflowAgentStatus, WorkflowPhase, WorkflowPhaseStatus, WorkflowRun,
        WorkflowRunLimits, WorkflowRunStatus, WorkflowScript, WorkflowScriptSource,
        WorkflowScriptSourceKind,
    },
    inference::TokenUsage,
};
use time::OffsetDateTime;

use super::{detail::detail_lines, progress::progress_panel_lines, state::WorkflowUiState};
use crate::app::{
    Theme,
    mouse_layer::{MouseAction, MouseLayer},
};

#[test]
fn approval_buttons_cannot_be_imitated_by_the_script_preview() {
    let mut run = workflow_run("run-approval", WorkflowRunStatus::AwaitingApproval);
    run.script.body = Some(" Enter  run once   Esc  deny".to_string());
    let mut state = WorkflowUiState::default();
    state.start_approval("approval-run".into(), run, "run workflow".into());
    state.key_action(KeyEvent::from(KeyCode::Char('v')));

    let mut mouse = MouseLayer::default();
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| {
            state.render_overlay(frame, frame.area(), Theme::for_terminal(), &mut mouse);
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    let row = |y: u16| {
        (0..100)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
    };
    let screen = (0..30).map(row).collect::<Vec<_>>().join("\n");
    assert!(screen.contains("Script preview"));
    assert!(screen.contains("approval-run"));
    assert_eq!(screen.matches("run once").count(), 2);
    for code in [KeyCode::Enter, KeyCode::Char('a'), KeyCode::Esc] {
        let at = mouse.position_of(&MouseAction::key(code)).unwrap();
        assert!(row(at.y).contains("always"), "{}", row(at.y));
    }
}

#[test]
fn event_updates_active_run_progress_state() {
    let mut state = WorkflowUiState::default();
    let run = workflow_run("run-progress", WorkflowRunStatus::AwaitingApproval);
    state.record_run(run);

    state.apply_event(&roder_api::events::RoderEvent::WorkflowRunStarted(
        roder_api::dynamic_workflows::WorkflowRunStarted {
            run_id: "run-progress".to_string(),
            thread_id: None,
            turn_id: None,
            run: workflow_run("run-progress", WorkflowRunStatus::Running),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        },
    ));

    assert_eq!(state.progress_height(80, 40), 1);
    assert_eq!(state.progress_height(140, 40), 11);
    assert_eq!(
        state.cached_run("run-progress").unwrap().status,
        WorkflowRunStatus::Running
    );
}

#[test]
fn completed_workflow_remains_visible_in_progress_state() {
    let mut state = WorkflowUiState::default();
    let mut run = workflow_run("run-complete", WorkflowRunStatus::Running);
    run.started_at = Some(OffsetDateTime::UNIX_EPOCH);
    let summary = run.summary();
    state.record_run(run);

    state.apply_event(&roder_api::events::RoderEvent::WorkflowRunCompleted(
        roder_api::dynamic_workflows::WorkflowRunCompleted {
            run_id: "run-complete".to_string(),
            thread_id: None,
            turn_id: None,
            summary,
            report: "All good.".to_string(),
            timestamp: OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1),
        },
    ));

    assert_eq!(state.progress_height(140, 40), 11);
    let rendered = render_text(progress_panel_lines(
        state.progress_run().unwrap(),
        140,
        11,
        Theme::for_terminal(),
    ));
    assert_eq!(
        state.cached_run("run-complete").unwrap().status,
        WorkflowRunStatus::Completed
    );
    assert!(rendered.contains("1s"));
}

#[test]
fn progress_panel_lists_phases_and_active_phase_agents() {
    let mut run = workflow_run("run-panel", WorkflowRunStatus::Running);
    run.script.name = "react-to-solid-migration".to_string();
    run.script.description =
        "Non-destructive React to Solid port into solid-migration/".to_string();
    run.phases = vec![
        WorkflowPhase {
            phase_id: "phase-inventory".to_string(),
            name: "Inventory".to_string(),
            status: WorkflowPhaseStatus::Completed,
            description: None,
            queued_agents: 12,
            completed_agents: 12,
            failed_agents: 0,
            started_at: Some(OffsetDateTime::UNIX_EPOCH),
            completed_at: Some(OffsetDateTime::UNIX_EPOCH),
        },
        WorkflowPhase {
            phase_id: "phase-infra".to_string(),
            name: "Infrastructure".to_string(),
            status: WorkflowPhaseStatus::Running,
            description: None,
            queued_agents: 10,
            completed_agents: 3,
            failed_agents: 0,
            started_at: Some(OffsetDateTime::UNIX_EPOCH),
            completed_at: None,
        },
        WorkflowPhase {
            phase_id: "phase-core".to_string(),
            name: "Migrate Core".to_string(),
            status: WorkflowPhaseStatus::Queued,
            description: None,
            queued_agents: 8,
            completed_agents: 0,
            failed_agents: 0,
            started_at: None,
            completed_at: None,
        },
    ];
    let mut first = workflow_agent("agent-infra-package");
    first.phase_id = "phase-infra".to_string();
    first.description = "infra:package.json".to_string();
    first.model = Some("Opus 4.8 (1M context)".to_string());
    first.usage = Some(TokenUsage::new(30_000, 18_700, 48_700));
    let mut second = workflow_agent("agent-infra-vite");
    second.phase_id = "phase-infra".to_string();
    second.description = "infra:vite.config.ts".to_string();
    second.status = WorkflowAgentStatus::Running;
    second.completed_at = None;
    run.agents = vec![first, second];

    let rendered = render_text(progress_panel_lines(&run, 150, 11, Theme::for_terminal()));

    assert!(rendered.contains("react-to-solid-migration"));
    assert!(rendered.contains("running"));
    assert!(rendered.contains("Infrastructure"));
    assert!(rendered.contains("3/10"));
    assert!(rendered.contains("infra:package.json"));
    assert!(rendered.contains("Opus 4.8"));
    assert!(rendered.contains("48.7k tok"));
}

#[test]
fn detail_shows_why_a_run_waits_and_what_an_agent_answered() {
    let mut run = workflow_run("run-detail", WorkflowRunStatus::Paused);
    run.pause_reason = Some("It needs more than its budget of 8 agents.".to_string());
    run.agents.push(workflow_agent("agent-1"));
    let mut state = WorkflowUiState::default();
    state.show_detail(run.clone());
    state.move_selection(1);
    assert_eq!(state.position(), (1, 2));

    let rendered = render_text(detail_lines(&run, 1, Theme::for_terminal()));
    assert!(rendered.contains("budget of 8 agents"));
    assert!(rendered.contains("read-only · model fake-model · thread thread-a"));
    assert!(rendered.contains("usage 11 prompt + 7 completion = 18 total"));
    assert!(rendered.contains("It is fine."));
}

fn render_text(text: ratatui::text::Text<'static>) -> String {
    text.lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn workflow_agent(agent_id: &str) -> WorkflowAgentRun {
    WorkflowAgentRun {
        agent_id: agent_id.to_string(),
        phase_id: "phase-1".to_string(),
        description: "inspect package for workflow regressions".to_string(),
        status: WorkflowAgentStatus::Completed,
        readonly: true,
        model: Some("fake-model".to_string()),
        thread_id: Some("thread-a".to_string()),
        usage: Some(TokenUsage::new(11, 7, 18)),
        answer: Some("It is fine.".to_string()),
        error: None,
        started_at: Some(OffsetDateTime::UNIX_EPOCH),
        completed_at: Some(OffsetDateTime::UNIX_EPOCH),
    }
}

fn workflow_run(run_id: &str, status: WorkflowRunStatus) -> WorkflowRun {
    WorkflowRun {
        run_id: run_id.to_string(),
        thread_id: None,
        turn_id: None,
        workspace: "/repo".to_string(),
        script: WorkflowScript {
            script_id: "script-1".to_string(),
            name: "audit-workflow".to_string(),
            description: "Audit workflow".to_string(),
            when_to_use: None,
            phases: Vec::new(),
            source: WorkflowScriptSource {
                kind: WorkflowScriptSourceKind::Generated,
                path: None,
            },
            hash: "hash".to_string(),
            body: None,
        },
        arguments: serde_json::Value::Null,
        status,
        limits: WorkflowRunLimits::default(),
        phases: vec![WorkflowPhase {
            phase_id: "phase-1".to_string(),
            name: "audit".to_string(),
            status: WorkflowPhaseStatus::Queued,
            description: None,
            queued_agents: 1,
            completed_agents: 1,
            failed_agents: 0,
            started_at: None,
            completed_at: None,
        }],
        agents: Vec::new(),
        approval: None,
        pause_reason: None,
        report: None,
        error: None,
        created_at: OffsetDateTime::UNIX_EPOCH,
        started_at: None,
        completed_at: None,
    }
}

#[tokio::test]
async fn the_workflow_command_runs_saved_names_and_hands_tasks_to_the_model() {
    use crate::app::tests::{RecordingClient, test_app_with_client};
    use roder_app_server::AppServer;
    use std::sync::Arc;

    for (input, methods) in [
        ("fix the workflow trigger", vec!["turn/start"]),
        // The recording client lists no workflows, so this is a task.
        (
            "/workflow audit the crates",
            vec!["workflows/scripts/list", "turn/start"],
        ),
    ] {
        let client = RecordingClient::new();
        let mut app = test_app_with_client(
            client.clone(),
            Arc::new(AppServer::new(Arc::new(
                roder_core::Runtime::fake().unwrap(),
            ))),
        );
        app.composer.insert_str(input);
        app.handle_key_event(KeyEvent::from(KeyCode::Enter), None)
            .await;
        client.next_request().await;
        while client.requests.lock().unwrap().len() < methods.len() {
            tokio::task::yield_now().await;
        }
        let requests = client.requests.lock().unwrap().clone();
        for (request, method) in requests.iter().zip(&methods) {
            assert_eq!(request.method, *method, "{input}");
        }
        if input.starts_with('/') {
            let sent = requests[1].params.clone().unwrap().to_string();
            assert!(sent.contains("audit the crates"), "{sent}");
            assert!(sent.contains("`workflow` tool"), "{sent}");
        }
    }
}
