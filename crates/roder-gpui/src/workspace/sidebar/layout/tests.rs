use super::{Bookmark, Layout, Layouts, Row, RowCache, Target, ThreadKey, group_automations};
use std::{rc::Rc, sync::Arc};

fn key(id: &str) -> ThreadKey {
    ThreadKey::new("roder", id)
}

#[test]
fn split_group_follows_pane_order_without_displacing_saved_bookmarks() {
    let cache = RowCache::default();
    let mut layout = Layout::default();
    layout.toggle(bookmark("pinned"));
    let history = Arc::from([bookmark("pinned").thread(), bookmark("closed").thread()]);
    let live = vec![(1, Some(key("pinned"))), (2, None), (3, None)];
    let rows = cache.rows(live.clone(), &history, &layout);
    let grouped = cache.grouped(vec![3, 1], rows.clone());
    assert_eq!(
        &*grouped,
        &[
            Row::Section("Open panes"),
            Row::Open(3),
            Row::Open(1),
            Row::Section("Threads"),
            Row::Open(2),
            Row::Section("Recent"),
            Row::Recent(1),
        ]
    );
    assert!(Rc::ptr_eq(
        &grouped,
        &cache.grouped(vec![3, 1], rows.clone())
    ));
    let swapped = cache.grouped(vec![1, 3, 2], rows.clone());
    assert_eq!(
        &swapped[1..5],
        &[
            Row::Open(1),
            Row::Open(3),
            Row::Open(2),
            Row::Section("Recent")
        ]
    );
    let replaced = cache.grouped(vec![2, 3], rows.clone());
    assert_eq!(&replaced[3..5], &[Row::Section("Bookmarked"), Row::Open(1)]);
    assert!(Rc::ptr_eq(&rows, &cache.rows(live, &history, &layout)));
}

#[test]
fn automations_get_one_section_and_leave_no_empty_headings() {
    let rows = [
        Row::Section("Bookmarked"),
        Row::Open(1),
        Row::Section("Threads"),
        Row::Open(2),
        Row::Section("Recent"),
        Row::Recent(3),
        Row::Recent(4),
    ];
    let grouped = group_automations(&rows, |row| matches!(row, Row::Open(1) | Row::Recent(3)));
    assert_eq!(
        &*grouped,
        &[
            Row::Section("Automations"),
            Row::Open(1),
            Row::Recent(3),
            Row::Section("Threads"),
            Row::Open(2),
            Row::Section("Recent"),
            Row::Recent(4),
        ]
    );
    // Open threads normally start the list without a heading.
    let grouped = group_automations(&[Row::Open(1), Row::Open(2)], |row| row == Row::Open(2));
    assert_eq!(
        &*grouped,
        &[
            Row::Section("Automations"),
            Row::Open(2),
            Row::Section("Threads"),
            Row::Open(1),
        ]
    );
    let all = group_automations(&rows[4..6], |_| true);
    assert_eq!(&*all, &[Row::Section("Automations"), Row::Recent(3)]);
}

#[test]
fn attached_threads_only_appear_once_in_the_sidebar() {
    let mut layout = Layout::default();
    layout.toggle(bookmark("pinned"));
    let history = ["pinned", "open", "other", "closed"].map(|id| bookmark(id).thread());
    let live = [
        (1, Some(key("pinned"))),
        (2, Some(key("open"))),
        (3, Some(ThreadKey::new("pi", "other"))),
    ];
    assert_eq!(
        &*layout.rows(&live, &history),
        &[
            Row::Section("Bookmarked"),
            Row::Open(1),
            Row::Section("Threads"),
            Row::Open(2),
            Row::Open(3),
            Row::Section("Recent"),
            Row::Recent(2),
            Row::Recent(3),
        ]
    );
}

fn bookmark(id: &str) -> Bookmark {
    Bookmark {
        key: key(id),
        title: format!("Thread {id}"),
    }
}

#[test]
fn bookmarks_follow_live_history_and_offline_threads_by_backend() {
    let mut layout = Layout::default();
    layout.toggle(bookmark("a"));
    layout.toggle(bookmark("b"));
    let other = ThreadKey::new("another", "a");
    let rows = layout.rows(&[(1, Some(other)), (2, Some(key("b")))], &[]);
    assert_eq!(
        &*rows,
        &[
            Row::Section("Bookmarked"),
            Row::Saved(0),
            Row::Open(2),
            Row::Section("Threads"),
            Row::Open(1)
        ]
    );
    let history = [bookmark("a").thread(), bookmark("z").thread()];
    let rows = layout.rows(&[(5, Some(key("b")))], &history);
    assert_eq!(
        &*rows,
        &[
            Row::Section("Bookmarked"),
            Row::Recent(0),
            Row::Open(5),
            Row::Section("Recent"),
            Row::Recent(1)
        ]
    );
    layout.toggle(bookmark("a"));
    assert!(!layout.bookmarked(&key("a")));
    assert_eq!(
        &*layout.rows(&[(5, Some(key("b")))], &history),
        &[
            Row::Section("Bookmarked"),
            Row::Open(5),
            Row::Section("Recent"),
            Row::Recent(0),
            Row::Recent(1)
        ]
    );
}

#[test]
fn reordering_and_crossing_bookmark_boundary_survive_restart_by_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut layouts = Layouts::default();
    let mut local = Layout::default();
    let project = Target::Local("/src".into());
    let remote = Target::Ssh("ssh://dev/src".into());
    assert!(local.move_to(bookmark("c"), &key("a"), vec![key("a"), key("b"), key("c")]));
    assert_eq!(local.order, [key("c")]);
    let live = [(7, Some(key("a"))), (9, Some(key("b")))];
    let recent = [bookmark("c").thread()];
    assert_eq!(
        &*local.rows(&live, &recent),
        &[Row::Recent(0), Row::Open(7), Row::Open(9)]
    );
    local.toggle(bookmark("b"));
    assert!(local.move_to(bookmark("a"), &key("b"), vec![key("c"), key("a")]));
    assert_eq!(local.bookmarks, [bookmark("a"), bookmark("b")]);
    assert!(local.move_to(bookmark("a"), &key("b"), vec![key("c")]));
    assert_eq!(local.bookmarks, [bookmark("b"), bookmark("a")]);
    assert!(local.move_to(bookmark("a"), &key("c"), vec![key("c")]));
    assert_eq!(local.order, [key("c"), key("a")]);
    assert_eq!(local.bookmarks, [bookmark("b")]);
    layouts
        .save(dir.path(), project.clone(), local.clone())
        .unwrap();
    let mut ssh = Layout::default();
    ssh.toggle(bookmark("a"));
    layouts
        .save(dir.path(), remote.clone(), ssh.clone())
        .unwrap();
    let restored = Layouts::load(dir.path());
    assert_eq!(restored.get(&remote), &ssh);
    assert_eq!(restored.get(&project), &local);
    let reopened = [
        (23, Some(key("b"))),
        (41, Some(key("a"))),
        (12, Some(key("c"))),
    ];
    assert_eq!(
        &*restored.get(&project).rows(&reopened, &[]),
        &[
            Row::Section("Bookmarked"),
            Row::Open(23),
            Row::Section("Threads"),
            Row::Open(12),
            Row::Open(41)
        ]
    );
}

#[test]
fn new_threads_stay_first_above_a_manual_order_while_and_after_attaching() {
    let mut layout = Layout::default();
    // Without a manual order, the list of open threads is already newest first.
    assert!(!layout.place_first(&key("new")));
    assert!(layout.move_to(bookmark("b"), &key("a"), vec![key("a"), key("b")]));
    let old = [(1, Some(key("a"))), (2, Some(key("b")))];
    let live = |key| [&[(3, key)][..], &old[..]].concat();
    let expected = [Row::Open(3), Row::Open(2), Row::Open(1)];
    assert_eq!(&*layout.rows(&live(None), &[]), &expected);
    assert!(layout.place_first(&key("new")));
    assert_eq!(&*layout.rows(&live(Some(key("new"))), &[]), &expected);
    assert!(!layout.place_first(&key("new")));
    // It can still be moved down afterwards.
    let shown = vec![key("new"), key("b"), key("a")];
    assert!(layout.move_to(bookmark("new"), &key("a"), shown));
    assert_eq!(
        &*layout.rows(&live(Some(key("new"))), &[]),
        &[Row::Open(2), Row::Open(1), Row::Open(3)]
    );
}

#[test]
fn reordered_history_stays_together_under_recent() {
    let mut layout = Layout::default();
    assert!(layout.move_to(bookmark("c"), &key("b"), vec![key("a"), key("b"), key("c")]));
    let rows = layout.rows(
        &[(1, Some(key("a")))],
        &[bookmark("b").thread(), bookmark("c").thread()],
    );
    assert_eq!(
        &*rows,
        &[
            Row::Open(1),
            Row::Section("Recent"),
            Row::Recent(1),
            Row::Recent(0)
        ]
    );
}

#[test]
fn live_reordering_does_not_erase_unloaded_history_or_accept_stale_targets() {
    let mut layout = Layout {
        order: vec![key("saved")],
        ..Default::default()
    };
    let original = layout.clone();
    assert!(!layout.move_to(bookmark("a"), &key("a"), vec![key("a")]));
    assert!(!layout.move_to(bookmark("a"), &key("missing"), vec![key("a")]));
    assert!(!layout.move_to(bookmark("missing"), &key("a"), vec![key("a")]));
    assert_eq!(layout, original);
    assert!(layout.move_to(bookmark("a"), &key("b"), vec![key("a"), key("b")]));
    assert_eq!(layout.order, [key("b"), key("a"), key("saved")]);
}

#[test]
fn streaming_reuses_rows_while_history_and_attachment_changes_rebuild_them() {
    let cache = RowCache::default();
    let mut layout = Layout::default();
    let recent = Arc::from([bookmark("a").thread(), bookmark("b").thread()]);
    let rows = cache.rows(vec![(3, None)], &recent, &layout);
    assert!(Rc::ptr_eq(
        &rows,
        &cache.rows(vec![(3, None)], &recent, &layout)
    ));
    let history = Arc::from([bookmark("b").thread()]);
    let live = vec![(3, Some(key("a")))];
    let next = cache.rows(live.clone(), &history, &layout);
    assert_eq!(
        &*next,
        &[Row::Open(3), Row::Section("Recent"), Row::Recent(0)]
    );
    layout.toggle(bookmark("b"));
    cache.clear();
    let next = cache.rows(live, &history, &layout);
    assert_eq!(
        &*next,
        &[
            Row::Section("Bookmarked"),
            Row::Recent(0),
            Row::Section("Threads"),
            Row::Open(3)
        ]
    );
}
