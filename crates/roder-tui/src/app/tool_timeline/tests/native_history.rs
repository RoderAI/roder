use super::*;
use roder_protocol::{Item, ThreadItemStatus};
use std::sync::Arc;

#[test]
fn repeated_errors_coalesce_across_frames_but_not_across_messages() {
    let mut timeline = TimelineState::default();
    for _ in 0..8 {
        timeline.push_error("offline");
        assert_eq!(timeline.native_messages(dark_theme()).len(), 1);
    }
    assert_eq!(
        timeline.native_messages(dark_theme())[0].detail.as_deref(),
        Some("8")
    );
    timeline.push_user("try again".to_owned());
    timeline.push_error("offline");
    assert_eq!(timeline.native_messages(dark_theme()).len(), 3);
}

fn user(index: usize) -> Item {
    Item::UserMessage {
        id: index.to_string(),
        text: format!("prompt {index}"),
        images: vec![],
        status: None,
    }
}

#[test]
fn native_live_patch_tracks_the_tail_and_restores_full_preview() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "p", "apply_patch", "");
    timeline.record_tool_delta("p", "*** Begin Pat");
    let start = timeline.native_messages(dark_theme());
    assert_eq!(start[0].tools[0].title, "Applying patch");
    assert!(start[0].tools[0].subject.is_empty());
    timeline.record_tool_delta("p", "ch\n*** Update File: src/a\n@@\n-old\n+new\n*** Add File: src/b\n+1\n+2\n+3\n+4\n+5\n+6\n+7");
    let rows = timeline.native_messages(dark_theme());
    let call = &rows[0].tools[0];
    assert_eq!(call.title, "Adding b");
    let patch = call.live_patch.as_ref().unwrap();
    assert_eq!((patch.additions, patch.removals), (8, 1));
    assert_eq!(patch.lines, ["+2", "+3", "+4", "+5", "+6", "+7"]);
    timeline.record_tool_delta("p", "\n*** End Patch");
    timeline.record_tool_completed("p", false, None);
    let done = timeline.native_messages(dark_theme());
    let call = &done[0].tools[0];
    assert!(call.live_patch.is_none());
    assert_eq!(call.title, "Edited 2 files (+8 -1)");
    assert_eq!(call.diff[0].0, "src/a");
}

#[test]
fn native_live_patch_decodes_partial_json_and_ignores_context() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "p", "apply_patch", "");
    timeline.record_tool_delta(
        "p",
        r#"{"patch":"*** Begin Patch\n*** Update File: a\n@@\n context\n---old\n+++new"#,
    );
    let rows = timeline.native_messages(dark_theme());
    let patch = rows[0].tools[0].live_patch.as_ref().unwrap();
    assert_eq!((patch.additions, patch.removals), (1, 1));
    assert_eq!(patch.lines, ["---old", "+++new"]);
}

#[test]
fn native_completed_reply_updates_only_the_final_row_and_preserves_the_terminal_summary() {
    let mut timeline = TimelineState::default();
    let summary = TurnCompletedSummary {
        elapsed: Duration::from_secs(20),
        wall_elapsed: Some(Duration::from_secs(615)),
        input_tokens: 10,
        output_tokens: 20,
        reasoning_tokens: None,
        thread_tokens: 30,
    };
    timeline.push_user("question");
    timeline.push_assistant_delta("checking", Some("commentary".into()));
    timeline.push_assistant_delta_streaming("answer", Some("final_answer".into()));
    timeline.push_system("notice");
    timeline.push_system("more");
    let live = timeline.native_messages(dark_theme());
    timeline.push_turn_completed(summary.clone());
    let done = timeline.native_messages(dark_theme());
    assert!(live.iter().all(|row| row.completed_reply.is_none()));
    assert_eq!(
        done[2].completed_reply,
        Some(NativeCompletedReply {
            saved_turn: None,
            elapsed: summary.wall_elapsed
        })
    );
    assert_eq!(done.last().unwrap().role, "Turn");
    timeline.push_user("follow-up");
    timeline.push_assistant_delta("checking again", Some("commentary".into()));
    timeline.push_turn_completed(summary);
    let rows = timeline.native_messages(dark_theme());
    assert_eq!(
        rows.iter()
            .filter(|row| row.completed_reply.is_some())
            .count(),
        1
    );
}

#[test]
fn paged_history_reuses_rows_while_the_tail_streams_and_composer_repaints() {
    let mut timeline = TimelineState::default();
    timeline.push_user("latest");
    timeline.push_assistant_delta("answer", None);
    let theme = dark_theme();
    let initial = timeline.native_messages(theme);
    let mut prior = initial.clone();
    for page in (0..100).rev() {
        let start = page * 120;
        timeline.prepend_history((start..start + 120).map(user).map(Into::into).collect());
        let next = timeline.native_messages(theme);
        assert_eq!(next.len(), prior.len() + 120);
        assert!(Arc::ptr_eq(&prior[0], &next[120]));
        assert!(Arc::ptr_eq(&initial[1], next.last().unwrap()));
        assert_eq!(next[0].text, format!("prompt {start}"));
        prior = next;
    }
    for _ in 0..100 {
        assert!(Arc::ptr_eq(&prior, &timeline.native_messages(theme)));
    }

    timeline.push_assistant_delta(" in progress", None);
    timeline.prepend_history(vec![user(20_000).into()]);
    let next = timeline.native_messages(theme);
    assert!(Arc::ptr_eq(&prior[11_000], &next[11_001]));
    assert_eq!(initial[1].text, "answer");
    assert_eq!(next.last().unwrap().text, "answer in progress");
    let mut recolored = theme;
    recolored.text = Color::Red;
    let changed = timeline.native_messages(recolored);
    assert_eq!(changed[0].color, Color::Red);
    assert_eq!(changed[1].text, "prompt 0");
}

#[test]
fn plan_summary_keeps_raw_steps_out_of_the_headline() {
    let mut timeline = TimelineState::default();
    let args = r#"{"plan":[{"step":"Verify","status":"pending"}]}"#;
    record_tool(&mut timeline, "plan", "update_plan", args);
    let messages = timeline.native_messages(dark_theme());
    let call = &messages[0].tools[0];
    assert_eq!(call.title, "Update plan");
    assert!(call.subject.is_empty());
    assert!(call.input.contains("Verify"));
}

#[test]
fn cached_tool_groups_merge_across_both_ends_and_match_a_fresh_render() {
    let mut timeline = TimelineState::default();
    let theme = dark_theme();
    record_tool(&mut timeline, "first", "read_file", "{}");
    timeline.push_user("next");
    record_tool(&mut timeline, "second", "read_file", "{}");
    let before = timeline.native_messages(theme);
    timeline.prepend_history(vec![
        Item::ToolExecution {
            id: "older".into(),
            tool_call_id: "earlier".into(),
            tool_name: "read_file".into(),
            input: None,
            output: Some("content".into()),
            error: None,
            status: ThreadItemStatus::Completed,
        }
        .into(),
    ]);
    timeline.push_terminal_notice("configuration change");
    record_tool(&mut timeline, "third", "read_file", "{}");
    let (after, cursor) = timeline.native_frame(theme);
    assert_eq!(
        cursor, 0,
        "the prepended tool joined the existing first row"
    );
    assert_eq!(after.len(), 3);
    assert_eq!(before[0].tools.len(), 1);
    assert_eq!(after[0].tools.len(), 2);
    assert_eq!(after[2].tools.len(), 2);
    assert!(Arc::ptr_eq(&before[1], &after[1]));
    timeline.invalidate_render_cache();
    assert_eq!(after, timeline.native_messages(theme));
}

#[test]
fn native_cursor_counts_only_visible_prepends_across_changed_tail_and_coalesced_frames() {
    let mut timeline = TimelineState::default();
    let theme = dark_theme();
    timeline.push_user("current");
    timeline.push_assistant_delta("partial", None);
    let (old, cursor) = timeline.native_frame(theme);
    assert_eq!(cursor, 0);
    timeline.focus_latest();
    assert!(Arc::ptr_eq(&old, &timeline.native_messages(theme)));
    timeline.prepend_history(vec![
        user(2).into(),
        Item::Reasoning {
            id: "hidden".into(),
            content: vec!["hidden".into()],
            summary: vec![],
            status: None,
        }
        .into(),
    ]);
    timeline.push_assistant_delta(" more", None);
    timeline.push_user("live");
    timeline.invalidate_render_cache();
    let (rows, cursor) = timeline.native_frame(theme);
    assert_eq!(cursor, 1);
    assert_eq!(rows[cursor].text, "current");
    assert_eq!(rows[cursor + 1].text, "partial more");
    assert_eq!(rows[cursor + 2].text, "live");
    timeline.prepend_history(vec![user(1).into()]);
    let (rows, cursor) = timeline.native_frame(theme);
    assert_eq!(cursor, 2);
    assert_eq!(rows[cursor].text, "current");
}

#[test]
fn consecutive_image_views_share_an_ordered_gallery_across_live_updates() {
    let mut timeline = TimelineState::default();
    timeline.set_image_origin(ImageOrigin::local("/project".into()));
    record_tool(&mut timeline, "a", "view_image", r#"{"path":"check.png"}"#);
    timeline.record_tool_completed("a", false, None);
    let single = timeline.native_messages(dark_theme());
    record_tool(
        &mut timeline,
        "b",
        "functions.view_image",
        r#"{"path":"mobile.png"}"#,
    );
    assert_eq!(timeline.native_messages(dark_theme()).len(), 2);
    timeline.record_tool_completed("b", false, None);
    let rows = timeline.native_messages(dark_theme());
    assert_eq!(single[0].images.len(), 1);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tools.len(), 2);
    assert_eq!(
        rows[0].images,
        ["check.png", "mobile.png"].map(|p| std::path::Path::new("/project").join(p))
    );
    record_tool(&mut timeline, "read", "read_file", "{}");
    record_tool(&mut timeline, "c", "view_image", r#"{"path":"third.png"}"#);
    timeline.record_tool_completed("c", false, None);
    let rows = timeline.native_messages(dark_theme());
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].images.len(), 2);
    assert_eq!(rows[2].images.len(), 1);
}

#[test]
fn native_chrome_activity_keeps_the_latest_preview_in_its_own_group() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "before", "read", "");
    record_tool(&mut timeline, "a", "chrome_page_snapshot", "{}");
    timeline.record_tool_completed("a", false, None);
    timeline.attach_chrome_preview(
        "a",
        Some(&serde_json::json!({"chromePreview":"data:image/jpeg;base64,/9j/2Q=="})),
    );
    record_tool(&mut timeline, "b", "chrome_click", "{}");
    let rows = timeline.native_messages(dark_theme());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].images.len(), 1);
    assert_eq!(rows[1].tools[1].subject, "Clicking an element");
    let first = rows[1].images[0].clone();
    timeline.record_tool_completed("b", false, None);
    timeline.attach_chrome_preview(
        "b",
        Some(&serde_json::json!({"chromePreview":"https://example.org/image.jpg"})),
    );
    assert_eq!(timeline.native_messages(dark_theme())[1].images[0], first);
    timeline.attach_chrome_preview(
        "b",
        Some(&serde_json::json!({"chromePreview":"data:image/jpeg;base64,/9j/AAD/2Q=="})),
    );
    assert_ne!(timeline.native_messages(dark_theme())[1].images[0], first);
}
