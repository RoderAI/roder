use super::*;
use ratatui::{Terminal, backend::TestBackend};
use roder_api::{
    events::{InferenceEventReceived, TurnStarted},
    inference::{InferenceEvent, ReasoningDelta},
};
use time::OffsetDateTime;

fn reasoning(thread: &str, text: &str) -> RoderEvent {
    RoderEvent::InferenceEventReceived(InferenceEventReceived {
        thread_id: thread.to_string(),
        turn_id: format!("{thread}-turn"),
        event: InferenceEvent::ReasoningDelta(ReasoningDelta { text: text.into() }),
        timestamp: OffsetDateTime::now_utc(),
    })
}

fn record(state: &mut AgentActivityState, event: &RoderEvent) {
    state.record(
        event,
        ScrollSettings::default(),
        TimelineSettings::default(),
    );
}

fn screen(state: &mut AgentActivityState, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|f| {
            state.render(
                f,
                f.area(),
                Theme::for_terminal(),
                0,
                &mut MouseLayer::default(),
            )
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn interleaved_reasoning_keeps_independent_streams() {
    let mut state = AgentActivityState::default();
    record(&mut state, &reasoning("agent-a", "ALPHA "));
    record(&mut state, &reasoning("agent-b", "BETA "));
    record(&mut state, &reasoning("agent-a", "CONTINUED"));
    record(&mut state, &reasoning("agent-b", "FINISHED"));
    for agent in state.agents.values_mut() {
        agent.timeline.flush_streaming_animation();
    }
    state.open();
    state.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let rendered = screen(&mut state, 80, 20);
    assert!(rendered.contains("ALPHA CONTINUED"), "{rendered}");
    assert!(!rendered.contains("BETA"));
    state.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
    state.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    state.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let rendered = screen(&mut state, 80, 20);
    assert!(rendered.contains("BETA FINISHED"), "{rendered}");
    assert!(!rendered.contains("ALPHA"));
}

#[test]
fn reused_agent_turns_do_not_concatenate() {
    let mut state = AgentActivityState::default();
    for (turn, text) in [("first", "FIRST RESPONSE"), ("second", "SECOND RESPONSE")] {
        record(
            &mut state,
            &RoderEvent::TurnStarted(TurnStarted {
                thread_id: "reused-agent".to_string(),
                turn_id: turn.to_string(),
                runtime_profile: Default::default(),
                timestamp: OffsetDateTime::now_utc(),
            }),
        );
        record(
            &mut state,
            &RoderEvent::InferenceEventReceived(InferenceEventReceived {
                thread_id: "reused-agent".to_string(),
                turn_id: turn.to_string(),
                event: InferenceEvent::MessageDelta(roder_api::inference::MessageDelta {
                    text: text.to_string(),
                    phase: None,
                }),
                timestamp: OffsetDateTime::now_utc(),
            }),
        );
        record(
            &mut state,
            &RoderEvent::TurnCompleted(roder_api::events::TurnCompleted {
                thread_id: "reused-agent".to_string(),
                turn_id: turn.to_string(),
                usage: None,
                finish_reason: None,
                timestamp: OffsetDateTime::now_utc(),
            }),
        );
    }
    state.open();
    state.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let rendered = screen(&mut state, 80, 25);
    assert_eq!(rendered.matches("Turn started").count(), 2, "{rendered}");
    assert!(rendered.contains("FIRST RESPONSE"), "{rendered}");
    assert!(rendered.contains("SECOND RESPONSE"), "{rendered}");
    assert!(!rendered.contains("FIRST RESPONSESECOND RESPONSE"));
}

#[test]
fn completed_agent_messages_do_not_concatenate() {
    let mut state = AgentActivityState::default();
    let delta = |text: &str| {
        InferenceEvent::MessageDelta(roder_api::inference::MessageDelta {
            text: text.into(),
            phase: None,
        })
    };
    for event in [
        delta("FIRST RESPONSE"),
        InferenceEvent::OutputItemCompleted(serde_json::json!({ "type": "message" })),
        delta("SECOND RESPONSE"),
    ] {
        record(
            &mut state,
            &RoderEvent::InferenceEventReceived(InferenceEventReceived {
                thread_id: "agent".into(),
                turn_id: "turn".into(),
                event,
                timestamp: OffsetDateTime::now_utc(),
            }),
        );
    }
    record(
        &mut state,
        &RoderEvent::TurnCompleted(roder_api::events::TurnCompleted {
            thread_id: "agent".into(),
            turn_id: "turn".into(),
            usage: None,
            finish_reason: None,
            timestamp: OffsetDateTime::now_utc(),
        }),
    );
    state.open();
    state.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let rendered = screen(&mut state, 80, 25);
    assert!(rendered.contains("FIRST RESPONSE"), "{rendered}");
    assert!(rendered.contains("SECOND RESPONSE"), "{rendered}");
    assert!(!rendered.contains("FIRST RESPONSESECOND RESPONSE"));
}

#[test]
fn hosted_tool_events_are_kept_in_the_owning_stream() {
    use roder_api::inference::{HostedToolCallCompleted, HostedToolCallStarted};
    let mut state = AgentActivityState::default();
    for event in [
        InferenceEvent::HostedToolCallStarted(HostedToolCallStarted {
            id: "lookup".into(),
            name: "web_search".into(),
        }),
        InferenceEvent::HostedToolCallCompleted(HostedToolCallCompleted {
            id: "lookup".into(),
            name: "web_search".into(),
            arguments: "example query".into(),
        }),
    ] {
        record(
            &mut state,
            &RoderEvent::InferenceEventReceived(InferenceEventReceived {
                thread_id: "search-agent".into(),
                turn_id: "search-turn".into(),
                event,
                timestamp: OffsetDateTime::now_utc(),
            }),
        );
    }
    state.open();
    state.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let rendered = screen(&mut state, 80, 20);
    assert!(rendered.to_ascii_lowercase().contains("web"), "{rendered}");
    assert!(rendered.contains('\u{2714}'), "{rendered}");
    assert_eq!(state.count(), 1);
}

#[test]
fn overview_selection_is_full_width_in_light_and_dark_themes() {
    for dark in [false, true] {
        let theme = Theme::for_dark_background(dark);
        let mut state = AgentActivityState::default();
        record(&mut state, &reasoning("agent", "working"));
        state.open();
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        terminal
            .draw(|f| state.render(f, f.area(), theme, 0, &mut MouseLayer::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(79, 2)].bg, theme.selection_bg);
        assert_eq!(buffer[(3, 2)].fg, theme.selection_fg);
    }
}

#[test]
fn selection_does_not_jump_when_agents_arrive() {
    let mut state = AgentActivityState::default();
    record(&mut state, &reasoning("z-first", "first"));
    state.open();
    record(&mut state, &reasoning("a-second", "second"));
    state.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(state.inspecting.as_deref(), Some("z-first"));
    state.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(state.is_open());
    state.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!state.is_open());
}

#[test]
fn overview_is_bounded_and_selected_agent_stays_visible() {
    let mut state = AgentActivityState::default();
    for index in 0..60 {
        record(
            &mut state,
            &RoderEvent::TurnStarted(TurnStarted {
                thread_id: format!("{index:08}-agent"),
                turn_id: format!("turn-{index}"),
                runtime_profile: Default::default(),
                timestamp: OffsetDateTime::now_utc(),
            }),
        );
    }
    state.open();
    for _ in 0..59 {
        state.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    let rendered = screen(&mut state, 80, 12);
    assert!(rendered.contains("Agents (60)"));
    assert!(rendered.contains(">  00000059"), "{rendered}");
    assert!(rendered.contains("left/esc back"));
    // Very small terminals should clip safely without layout panics.
    screen(&mut state, 12, 3);
}

#[test]
fn native_activity_distinguishes_idle_waiting_and_failed() {
    let mut state = AgentActivityState::default();
    state.open();
    assert!(
        state
            .native(Theme::for_terminal())
            .unwrap()
            .description
            .contains("No agents running")
    );
    state.order.push("agent".into());
    state.agents.insert(
        "agent".into(),
        AgentActivity {
            label: "Worker".into(),
            status: "running",
            timeline: TimelineState::new(ScrollSettings::default(), TimelineSettings::default()),
        },
    );
    state.select_native(0);
    assert!(
        state
            .native(Theme::for_terminal())
            .unwrap()
            .description
            .contains("Waiting")
    );
    state.agents.get_mut("agent").unwrap().status = "failed";
    assert!(
        state
            .native(Theme::for_terminal())
            .unwrap()
            .description
            .contains("failed")
    );
}

#[test]
fn native_activity_reports_stream_disruption_instead_of_idle() {
    let mut state = AgentActivityState::default();
    state.open();
    assert!(state.stream_lagged());
    assert!(
        state
            .native(Theme::for_terminal())
            .unwrap()
            .description
            .contains("missed")
    );
    assert!(state.stream_closed());
    assert!(
        state
            .native(Theme::for_terminal())
            .unwrap()
            .description
            .contains("disconnected")
    );
    assert!(!state.stream_closed());
}
