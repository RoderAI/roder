use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};
use roder_api::{
    dynamic_workflows::{
        WorkflowAgentRun, WorkflowAgentStatus, WorkflowCostEstimate, WorkflowPhase,
        WorkflowPhaseStatus, WorkflowRun, WorkflowRunLimits, WorkflowRunStatus, WorkflowRunSummary,
        WorkflowScript, WorkflowScriptSource, WorkflowScriptSourceKind,
    },
    inference::TokenUsage,
};
use time::OffsetDateTime;

use super::{
    detail::detail_lines,
    progress::progress_panel_lines,
    state::{WorkflowUiAction, WorkflowUiState},
};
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
            status: WorkflowRunStatus::Running,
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
    let summary = run.summary.clone().unwrap();
    run.summary = None;
    state.record_run(run);

    state.apply_event(&roder_api::events::RoderEvent::WorkflowRunCompleted(
        roder_api::dynamic_workflows::WorkflowRunCompleted {
            run_id: "run-complete".to_string(),
            thread_id: None,
            turn_id: None,
            summary,
            timestamp: OffsetDateTime::UNIX_EPOCH,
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
        Some("Non-destructive React to Solid port into solid-migration/".to_string());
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
fn detail_selection_exposes_agent_trace_and_restart_action() {
    let mut state = WorkflowUiState::default();
    let mut run = workflow_run("run-detail", WorkflowRunStatus::Running);
    run.agents.push(workflow_agent("agent-1"));
    state.show_detail(run.clone());
    state.move_selection(1);

    assert_eq!(
        state.selected_agent_id(),
        Some(("run-detail".to_string(), "agent-1".to_string()))
    );
    assert_eq!(
        state.key_action(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
        Some(WorkflowUiAction::RestartSelectedAgent)
    );

    let rendered = render_text(detail_lines(&run, 1, Theme::for_terminal()));
    assert!(rendered.contains("trace thread-a/turn-a"));
    assert!(rendered.contains("usage 11 prompt + 7 completion = 18 total"));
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
        lane: None,
        model: Some("fake-model".to_string()),
        thread_id: Some("thread-a".to_string()),
        turn_id: Some("turn-a".to_string()),
        usage: Some(TokenUsage::new(11, 7, 18)),
        exit_reason: None,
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
        script: WorkflowScript {
            script_id: "script-1".to_string(),
            name: "audit-workflow".to_string(),
            description: Some("Audit workflow".to_string()),
            source: WorkflowScriptSource {
                kind: WorkflowScriptSourceKind::Generated,
                path: None,
                command_name: None,
                extension_id: None,
            },
            hash: "hash".to_string(),
            host_api_version: 1,
            arguments_schema: serde_json::json!({ "type": "object" }),
            body: None,
            limits: WorkflowRunLimits::default(),
            created_at: OffsetDateTime::UNIX_EPOCH,
            updated_at: OffsetDateTime::UNIX_EPOCH,
        },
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
        cost_estimate: Some(WorkflowCostEstimate {
            min_child_agents: 1,
            max_child_agents: 3,
            estimated_prompt_tokens: Some(1200),
            estimated_completion_tokens: None,
            warning: None,
        }),
        summary: Some(WorkflowRunSummary {
            run_id: run_id.to_string(),
            status,
            title: "audit-workflow".to_string(),
            phase_count: 1,
            completed_phase_count: 0,
            agent_count: 1,
            completed_agent_count: 0,
            failed_agent_count: 0,
            concurrency_peak: 1,
            usage: Some(TokenUsage::new(11, 7, 18)),
            elapsed_ms: Some(1200),
            report_preview: Some("report preview".to_string()),
        }),
        error: None,
        created_at: OffsetDateTime::UNIX_EPOCH,
        updated_at: OffsetDateTime::UNIX_EPOCH,
        started_at: None,
        completed_at: None,
    }
}

#[tokio::test]
async fn only_the_workflow_command_plans_a_workflow() {
    use crate::app::tests::{RecordingClient, test_app_with_client};
    use roder_app_server::AppServer;
    use std::sync::Arc;

    for (input, method) in [
        ("fix the workflow trigger", "turn/start"),
        ("/workflow audit the crates", "workflows/plan"),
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

        let request = client.next_request().await;
        assert_eq!(request.method, method, "{input}");
        if method == "workflows/plan" {
            assert_eq!(request.params.unwrap()["prompt"], "audit the crates");
            // The recording client returns no plan, so the command is restored.
            assert_eq!(crate::app::composer::composer_text(&app.composer), input);
        }
    }
}
