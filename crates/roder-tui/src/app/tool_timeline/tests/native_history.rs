use super::*;
use roder_protocol::{Item, ThreadItemStatus};
use std::sync::Arc;

fn user(index: usize) -> Item {
    Item::UserMessage {
        id: index.to_string(),
        text: format!("prompt {index}"),
        images: vec![],
        status: None,
    }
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
        timeline.prepend_history((start..start + 120).map(user).collect());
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
    timeline.prepend_history(vec![user(20_000)]);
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
fn cached_tool_groups_merge_across_both_ends_and_match_a_fresh_render() {
    let mut timeline = TimelineState::default();
    let theme = dark_theme();
    record_tool(&mut timeline, "first", "read_file", "{}");
    timeline.push_user("next");
    record_tool(&mut timeline, "second", "read_file", "{}");
    let before = timeline.native_messages(theme);
    timeline.prepend_history(vec![Item::ToolExecution {
        id: "older".into(),
        tool_call_id: "earlier".into(),
        tool_name: "read_file".into(),
        input: None,
        output: Some("content".into()),
        error: None,
        status: ThreadItemStatus::Completed,
    }]);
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
        user(2),
        Item::Reasoning {
            id: "hidden".into(),
            content: vec!["hidden".into()],
            summary: vec![],
            status: None,
        },
    ]);
    timeline.push_assistant_delta(" more", None);
    timeline.push_user("live");
    timeline.invalidate_render_cache();
    let (rows, cursor) = timeline.native_frame(theme);
    assert_eq!(cursor, 1);
    assert_eq!(rows[cursor].text, "current");
    assert_eq!(rows[cursor + 1].text, "partial more");
    assert_eq!(rows[cursor + 2].text, "live");
    timeline.prepend_history(vec![user(1)]);
    let (rows, cursor) = timeline.native_frame(theme);
    assert_eq!(cursor, 2);
    assert_eq!(rows[cursor].text, "current");
}
