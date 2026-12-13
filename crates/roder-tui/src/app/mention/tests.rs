use super::*;
use crate::app::tests::test_app;
use crate::app::{NativeInput, NativeSurface, composer_text};
use crossterm::event::Event;
use roder_api::skills::{SkillActivationState, SkillExposure, SkillSource};

fn skill(name: &str, description: &str) -> SkillDescriptor {
    SkillDescriptor {
        id: name.to_string(),
        name: name.to_string(),
        canonical_path: format!("test://{name}/SKILL.md"),
        source: SkillSource::Workspace,
        exposure: SkillExposure::Global,
        activation: SkillActivationState::Enabled,
        description: description.to_string(),
        short_description: None,
        experimental: false,
        diagnostics: Vec::new(),
        agent_metadata: None,
    }
}

#[test]
fn detects_file_token_at_cursor_end() {
    let token = active_mention_token("review @src/ma", 14).unwrap();
    assert_eq!(token.kind, MentionKind::File);
    assert_eq!(token.query, "src/ma");
}

#[test]
fn detects_skill_token_at_start_of_line() {
    let token = active_mention_token("$rev", 4).unwrap();
    assert_eq!(token.kind, MentionKind::Skill);
    assert_eq!(token.query, "rev");
}

#[test]
fn empty_token_opens_picker_immediately() {
    let token = active_mention_token("look at @", 9).unwrap();
    assert_eq!(token.kind, MentionKind::File);
    assert_eq!(token.query, "");
}

#[test]
fn ignores_email_like_at_signs() {
    assert_eq!(active_mention_token("mail me at foo@bar", 18), None);
}

#[test]
fn ignores_cursor_inside_token() {
    // Cursor before the trailing token chars -> not at the token end.
    assert_eq!(active_mention_token("@src/main", 4), None);
}

#[test]
fn skill_token_rejects_path_separators() {
    assert_eq!(active_mention_token("$a/b", 4), None);
}

#[test]
fn amounts_and_inline_symbols_leave_the_composer_alone() {
    for line in ["cost $20", "$2.99", "a@b.org", "a$b", r"\$rev", "a@@"] {
        assert_eq!(active_mention_token(line, line.chars().count()), None);
    }
    assert_eq!(
        active_mention_token("try $1pass", 10).unwrap().query,
        "1pass"
    );
}

#[test]
fn file_matches_rank_basename_hits_first() {
    let files = vec![
        "deep/nested/cargo_helpers.rs".to_string(),
        "Cargo.toml".to_string(),
    ];
    let matches = file_matches(&files, "cargo", MAX_VISIBLE_MENTIONS);
    assert_eq!(matches[0].insert, "@Cargo.toml");
    assert_eq!(matches[0].title, "Cargo.toml");
}

#[test]
fn skill_matches_filter_and_insert_dollar_token() {
    let candidates = skill_candidates(&[
        skill("review-environments", "Review verifiers environments"),
        skill("deep-research", "Research harness"),
    ]);
    let matches = candidate_matches(&candidates, "review", MAX_VISIBLE_MENTIONS);
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].insert, "$review-environments");
    assert_eq!(
        matches[0].subtitle.as_deref(),
        Some("Review verifiers environments")
    );
}

#[test]
fn namespaced_skill_uses_braced_insert() {
    let candidates = skill_candidates(&[skill("anthropic-skills:docx", "Word docs")]);
    assert_eq!(candidates[0].insert, "${anthropic-skills:docx}");
}

#[test]
fn empty_query_lists_all_candidates() {
    let candidates = skill_candidates(&[skill("a", ""), skill("b", "")]);
    assert_eq!(
        candidate_matches(&candidates, "", MAX_VISIBLE_MENTIONS).len(),
        2
    );
}

#[test]
fn menu_height_includes_header_row() {
    let matches = vec![MentionMatch {
        insert: "@a".to_string(),
        title: "a".to_string(),
        subtitle: None,
    }];
    assert_eq!(mention_menu_height(Some(&matches)), 2);
    assert_eq!(mention_menu_height(Some(&[])), 0);
    assert_eq!(mention_menu_height(None), 0);
}

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[tokio::test]
async fn flash_accepts_the_visible_skill_before_queueing() {
    let mut app = test_app();
    let (mut host, _port) = NativeSurface::new();
    app.active_turn_id = Some("busy".into());
    app.mention.skills = skill_candidates(
        &(0..18)
            .map(|i| skill(&format!("review-{i:02}"), "Read\n  the changes"))
            .collect::<Vec<_>>(),
    );
    app.composer.insert_str("Try 🧡 ");
    app.handle_input_event_on(key(KeyCode::Char('$')), Some(&mut host))
        .await;
    app.handle_input_event_on(key(KeyCode::Up), Some(&mut host))
        .await;
    let frame = app.native_view_state();
    assert_eq!(frame.selected_suggestion, 17);
    assert_eq!(frame.mentions[17].1, "$review-17\nRead the changes");
    app.handle_input_event_on(key(KeyCode::Enter), Some(&mut host))
        .await;
    assert_eq!(composer_text(&app.composer), "Try 🧡 $review-17 ");
    assert!(app.native_view_state().mentions.is_empty());
    assert!(app.visible_queued_prompts().next().is_none());
    app.handle_input_event_on(key(KeyCode::Enter), Some(&mut host))
        .await;
    assert_eq!(
        app.visible_queued_prompts().next().unwrap().1.display,
        "Try 🧡 $review-17"
    );
}

#[tokio::test]
async fn flash_escape_keeps_literal_text_without_a_hidden_completion() {
    let mut app = test_app();
    let (mut host, _port) = NativeSurface::new();
    app.skill_completion_cache = vec![skill("review", "Read changes")];
    app.mention.skills = skill_candidates(&app.skill_completion_cache);
    app.active_turn_id = Some("busy".into());
    app.handle_input_event_on(Event::Paste("$rev".into()), Some(&mut host))
        .await;
    assert_eq!(app.native_view_state().mentions[0].0, "$review");
    app.handle_input_event_on(key(KeyCode::Esc), Some(&mut host))
        .await;
    assert!(app.native_view_state().mentions.is_empty());
    assert!(app.confirm_dialog.is_none());
    app.handle_input_event_on(key(KeyCode::Enter), Some(&mut host))
        .await;
    assert_eq!(
        app.visible_queued_prompts().next().unwrap().1.display,
        "$rev"
    );
}

#[tokio::test]
async fn flash_at_uses_the_last_token_and_an_unmatched_query_does_not_trap_enter() {
    let mut app = test_app();
    let (mut host, _port) = NativeSurface::new();
    app.active_turn_id = Some("busy".into());
    app.mention.file_cache = Some(vec!["src/main.rs".into()]);
    app.composer.insert_str("make sure $ and ");
    app.handle_input_event_on(key(KeyCode::Char('@')), Some(&mut host))
        .await;
    assert!(
        app.native_view_state()
            .mentions
            .iter()
            .any(|m| m.0 == "@src/main.rs")
    );
    app.handle_input_event_on(Event::Paste("src/not_here".into()), Some(&mut host))
        .await;
    assert!(app.native_view_state().mentions.is_empty());
    app.handle_input_event_on(key(KeyCode::Enter), Some(&mut host))
        .await;
    assert_eq!(
        app.visible_queued_prompts().next().unwrap().1.display,
        "make sure $ and @src/not_here"
    );
}

#[tokio::test]
async fn flash_caret_and_click_only_replace_the_active_file_token() {
    let mut app = test_app();
    let (mut host, _port) = NativeSurface::new();
    app.mention.file_cache = Some(vec!["src/main.rs".into()]);
    app.composer.insert_str("Read @src/m please");
    let position = |column| NativeInput::PositionComposer {
        thread: "thread-test".into(),
        line: 0,
        column,
        extend: false,
    };
    app.handle_native_command(position(10), &mut host).await;
    assert!(app.native_view_state().mentions.is_empty());
    app.handle_native_command(position(11), &mut host).await;
    let frame = app.native_view_state();
    assert_eq!(frame.mentions[0].1, "@main.rs\nFile · src/main.rs");
    app.handle_native_command(NativeInput::Mention("@stale".into()), &mut host)
        .await;
    assert_eq!(composer_text(&app.composer), "Read @src/m please");
    app.handle_native_command(NativeInput::Mention(frame.mentions[0].0.clone()), &mut host)
        .await;
    assert_eq!(composer_text(&app.composer), "Read @src/main.rs please");
    assert_eq!(app.composer.cursor(), (0, 18));
    assert!(app.native_view_state().mentions.is_empty());
}

#[tokio::test]
async fn flash_tab_filters_and_shift_enter_keeps_a_newline() {
    let mut app = test_app();
    let (mut host, _port) = NativeSurface::new();
    app.mention.skills =
        skill_candidates(&[skill("check", "Audit"), skill("work:review", "Review")]);
    app.handle_input_event_on(Event::Paste("Use $".into()), Some(&mut host))
        .await;
    app.handle_input_event_on(key(KeyCode::Down), Some(&mut host))
        .await;
    assert_eq!(app.native_view_state().selected_suggestion, 1);
    app.handle_input_event_on(key(KeyCode::Char('r')), Some(&mut host))
        .await;
    assert_eq!(app.native_view_state().selected_suggestion, 0);
    app.handle_input_event_on(key(KeyCode::Tab), Some(&mut host))
        .await;
    assert_eq!(composer_text(&app.composer), "Use ${work:review} ");
    app.handle_input_event_on(key(KeyCode::Char('$')), Some(&mut host))
        .await;
    app.handle_input_event_on(
        Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT)),
        Some(&mut host),
    )
    .await;
    assert!(app.native_view_state().mentions.is_empty());
    assert!(composer_text(&app.composer).ends_with("$\n"));
}

#[test]
fn installed_plugins_share_at_with_files_and_skip_disabled_variants() {
    let record = |name: &str, state: &str| {
        serde_json::json!({
            "pluginId": name, "marketplaceId": "local", "variantKey": name,
            "identityKey": {"canonicalSlug": name, "normalizedName": name},
            "installPath": "/plugin", "installedAt": "2026-01-01T00:00:00Z", "state": state,
        })
    };
    let catalog = serde_json::from_value(serde_json::json!({"plugins": [
        record("docs", "installed"), record("docs", "installed"), record("other", "disabled"),
    ]}))
    .unwrap();
    let state = MentionState {
        plugins: native::plugin_candidates(catalog),
        ..Default::default()
    };
    let files = vec!["lib/doc".into()];
    let matches =
        |query| state.reference_rows(query, file_matches(&files, query, MAX_NATIVE_MENTIONS));
    let all = matches("");
    assert_eq!(all.len(), 2);
    assert_eq!(
        all[0].native_label(MentionKind::File),
        "@docs\nPlugin · local"
    );
    assert_eq!(matches("doc")[0].insert, "@lib/doc");
    assert_eq!(matches("docs")[0].insert, "@docs");
    assert!(matches("other").is_empty());
}
