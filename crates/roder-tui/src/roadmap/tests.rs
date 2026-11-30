use super::*;

#[test]
fn roadmap_mode_label_uses_file_name() {
    let state = RoadmapModeState::new(Some("roadmap/20-roadmapping-mode.md".to_string()));

    assert_eq!(state.label(), "20-roadmapping-mode.md");
}

#[test]
fn roadmap_mode_label_prompts_selection_without_plan() {
    let state = RoadmapModeState::new(None);

    assert_eq!(state.label(), "select");
}

#[test]
fn roadmap_model_loads_document_control_surface() {
    let workspace = temp_workspace();
    fs::write(workspace.join("roadmap/20-roadmapping-mode.md"), fixture()).unwrap();

    let state =
        RoadmapModeState::load(&workspace, Some("20-roadmapping-mode.md".to_string())).unwrap();

    assert_eq!(state.label(), "20-roadmapping-mode.md");
    assert_eq!(
        state.focused_task_id.as_deref(),
        Some("task-add-roadmap-tests")
    );
    let rendered = state
        .render_text()
        .lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("Plans"));
    assert!(rendered.contains("Task Queue"));
    assert!(rendered.contains("Agent Lanes"));
    assert!(rendered.contains("Validation Gate"));
    assert!(rendered.contains("Operator Surface"));
}

#[test]
fn roadmap_prompt_context_keeps_document_primary() {
    let mut state = RoadmapModeState::new(Some("roadmap/20-roadmapping-mode.md".to_string()));
    state.focused_task_id = Some("task-a".to_string());
    state.attach_thread("thread-a");

    let prompt = state.prompt_context("continue");

    assert!(prompt.contains("Roadmapping mode is active"));
    assert!(prompt.contains("Orchestrator contract:"));
    assert!(prompt.contains("roadmap_thread_spawn"));
    assert!(prompt.contains("Do not implement tasks in this thread."));
    assert!(prompt.contains("Selected roadmap: roadmap/20-roadmapping-mode.md"));
    assert!(prompt.contains("Focused task: task-a"));
    assert!(prompt.contains("Active workers: 1"));
    assert!(prompt.ends_with("continue"));
}

#[test]
fn roadmap_fan_out_targets_unchecked_unassigned_tasks_in_order() {
    let workspace = temp_workspace();
    fs::write(
        workspace.join("roadmap/30-fan-out.md"),
        "# Fan Out Plan\n\n**Goal:** Fan out workers.\n**Architecture:** Documents are primary state.\n**Tech Stack:** Rust.\n\n## Owned Paths\n\n- Modify: `crates/roder-roadmap/src/lib.rs`\n\n## Tasks\n\n- [x] Done task\n- [ ] First open task\n- [ ] Second open task\n- [ ] Third open task\n\nRun:\n\n```sh\ncargo test -p roder-roadmap\n```\n\nAcceptance:\n- Workers fan out.\n\n## Phase Acceptance\n\n- [ ] Works.\n",
    )
    .unwrap();
    let mut state = RoadmapModeState::load(&workspace, Some("30-fan-out.md".to_string())).unwrap();

    let all = state.fan_out_task_ids(8);
    assert_eq!(
        all,
        vec![
            "task-first-open-task".to_string(),
            "task-second-open-task".to_string(),
            "task-third-open-task".to_string(),
        ]
    );

    // A worker on a task removes it from fan-out targets; the cap bounds
    // how many tasks a single fan-out can claim.
    state.focused_task_id = Some("task-first-open-task".to_string());
    state.attach_thread("thread-a");
    assert_eq!(
        state.fan_out_task_ids(1),
        vec!["task-second-open-task".to_string()]
    );
}

#[test]
fn roadmap_model_supports_navigation_threads_validation_and_confirmation() {
    let workspace = temp_workspace();
    fs::write(workspace.join("roadmap/20-roadmapping-mode.md"), fixture()).unwrap();
    let mut state =
        RoadmapModeState::load(&workspace, Some("20-roadmapping-mode.md".to_string())).unwrap();

    assert_eq!(state.focus_next_task(), Some("task-wire-roadmap-keys"));
    assert_eq!(state.focus_previous_task(), Some("task-add-roadmap-tests"));
    state.attach_thread("thread-a");
    state.attach_thread("thread-b");
    assert_eq!(state.selected_thread_id.as_deref(), Some("thread-b"));
    assert_eq!(state.select_next_thread(), Some("thread-a"));
    assert_eq!(state.detach_selected_thread().as_deref(), Some("thread-a"));
    state.validate_selected_document();
    assert!(state.validation_diagnostics.is_empty());
    assert!(
        state
            .checkbox_toggle_confirmation()
            .unwrap()
            .contains("Evidence is required")
    );
}

#[test]
fn roadmap_model_renders_large_workspace_without_stack_pressure() {
    let workspace = temp_workspace();
    for index in 0..100 {
        fs::write(
            workspace
                .join("roadmap")
                .join(format!("{index:03}-roadmap.md")),
            fixture(),
        )
        .unwrap();
    }
    let state = RoadmapModeState::load(&workspace, None).unwrap();
    let rendered = state.render_text();

    assert_eq!(state.documents.len(), 100);
    assert!(
        rendered
            .lines
            .iter()
            .any(|line| line.spans.iter().any(|span| span.content.contains("Plans")))
    );
}

fn temp_workspace() -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("roadmap-tui-{unique}"));
    fs::create_dir_all(path.join("roadmap")).unwrap();
    path
}

fn fixture() -> String {
    "# Roadmapping Mode Implementation Plan\n\n**Goal:** Add roadmapping mode.\n**Architecture:** Roadmap documents are first-class state.\n**Tech Stack:** Rust.\n\n## Owned Paths\n\n- Modify: `crates/roder-tui/src/roadmap.rs`\n\n## Tasks\n\n- [ ] Add roadmap tests\n- [ ] Wire roadmap keys\n\nRun:\n\n```sh\ncargo test -p roder-tui roadmap\n```\n\nAcceptance:\n- Roadmap mode renders.\n\n## Phase Acceptance\n\n- [ ] TUI works.\n".to_string()
}
