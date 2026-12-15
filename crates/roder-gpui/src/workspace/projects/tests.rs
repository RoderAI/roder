use super::{Project, SavedSession, SavedTab, Tab, Target, reorder, session};
use gpui::{ListAlignment, ListState, px};
use std::path::PathBuf;
use tokio::sync::mpsc;

fn attached(id: usize, project: &Project) -> Tab {
    let host = match &project.target {
        Target::Local(_) => None,
        Target::Ssh(host) => Some(host.clone()),
    };
    Tab {
        id,
        project_id: project.id,
        host: host.clone(),
        content: crate::workspace::Content::Chat {
            refresh: Default::default(),
            input: mpsc::unbounded_channel().0,
        },
        frame: None,
        error: None,
        history: Default::default(),
        palette_scroll: Default::default(),
        chat_scroll: ListState::new(0, ListAlignment::Top, px(250.)),
        disclosures: Default::default(),
        surfaces: Default::default(),
        effort: Default::default(),
        restoring_draft: false,
        saved: Some(SavedTab {
            transcript_size: None,
            host,
            folder: None,
            selected: false,
            thread: format!("thread-{id}"),
            backend: "roder".into(),
            completion: Default::default(),
            location: roder_tui::NativeTabLocation::Thread,
            draft: format!("draft-{id}"),
            images: vec![format!("attachment-{id}.png").into()],
        }),
    }
}

#[test]
fn closed_thread_draft_survives_restart_and_only_matches_the_original_project_and_backend() {
    let dir = tempfile::tempdir().unwrap();
    let project = Project::new(1, Target::Local("/a/code".into()), false);
    let mut saved = project.snapshot(&[attached(1, &project)]).remove(0);
    saved.draft.clear();
    assert!(saved.has_draft());
    SavedSession {
        drafts: vec![saved.clone()],
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
    let mut drafts = SavedSession::read(dir.path()).unwrap().drafts;
    assert!(
        super::take_draft(
            &mut drafts,
            &Target::Local("/b/code".into()),
            "roder",
            "thread-1"
        )
        .is_none()
    );
    assert!(super::take_draft(&mut drafts, &project.target, "other", "thread-1").is_none());
    assert!(super::take_draft(&mut drafts, &project.target, "roder", "thread-1") == Some(saved));
    assert!(drafts.is_empty());
}

#[test]
fn project_indicators_only_visit_their_threads_and_shortcut_cycles_requests() {
    use super::super::alerts::{Alert, next_alert};
    use roder_tui::NativeAttention;

    let local = Project::new(1, Target::Local("/a/code".into()), false);
    let ssh = Project::new(2, Target::Ssh("ssh://host/b/code".into()), false);
    let one = attached(1, &local);
    let two = attached(2, &ssh);
    let three = attached(3, &local);
    let candidates = [
        (&one, Alert::Completed),
        (&two, Alert::Request(NativeAttention::Question)),
        (&three, Alert::Request(NativeAttention::Approval)),
    ];
    let target =
        |active, project| next_alert(candidates.into_iter(), active, project).map(|(t, _)| t.id);
    assert_eq!(target(1, Some(local.id)), Some(3));
    assert_eq!(target(3, Some(local.id)), Some(1));
    assert_eq!(target(1, Some(ssh.id)), Some(2));
    assert_eq!(target(2, None), Some(3));
    assert_eq!(target(3, None), Some(2));
    assert_eq!(target(3, Some(42)), None);
}

#[test]
fn moving_a_project_moves_its_whole_group_without_switching_threads() {
    let mut projects = vec![
        Project::new(1, Target::Local("/a/code".into()), true),
        Project::new(2, Target::Ssh("ssh://host/b/code".into()), false),
        Project::new(5, Target::Local("/c/code".into()), false),
    ];
    let tabs = [
        attached(1, &projects[0]),
        attached(2, &projects[1]),
        attached(3, &projects[0]),
        attached(4, &projects[1]),
        attached(5, &projects[2]),
    ];
    projects[0].selected = 3;
    projects[1].selected = 2;
    projects[2].selected = 5;
    assert!(reorder(&mut projects, 1, 5));
    assert_eq!(projects[2].id, 1);
    assert!(projects[2].bookmarked);
    let (saved, active, _) = Project::ordered_snapshot(&projects, &tabs, 1);
    assert_eq!(
        saved.iter().map(|s| s.thread.as_str()).collect::<Vec<_>>(),
        ["thread-2", "thread-4", "thread-5", "thread-1", "thread-3"]
    );
    assert_eq!(active, 4);
    assert_eq!(saved[active].draft, "draft-3");
    assert_eq!(saved[active].images, [PathBuf::from("attachment-3.png")]);
    assert_eq!(saved.iter().filter(|s| s.selected).count(), 3);
    assert!(saved[0].selected && saved[2].selected && saved[active].selected);
    assert!(reorder(&mut projects, 1, 2));
    assert!(!reorder(&mut projects, 2, 2));
    assert!(!reorder(&mut projects, 99, 2));
    assert_eq!(Project::ordered_snapshot(&projects, &tabs, 1).1, 1);
}

#[test]
fn closed_bookmark_keeps_drafts_in_the_window_and_only_an_address_in_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let window = dir.path().join("window");
    let local = Target::Local("/a/code".into());
    let ssh = Target::Ssh("ssh://host/b/code".into());
    let mut project = Project::new(1, ssh.clone(), true);
    project.selected = 2;
    let tabs = [attached(1, &project), attached(2, &project)];
    let other = Project::new(3, local.clone(), false);
    let session = SavedSession {
        tabs: other.snapshot(&[attached(3, &other)]),
        open_sidebars: vec![ssh.clone()],
        closed: project.snapshot(&tabs),
        ..Default::default()
    };
    session.save(&window).unwrap();
    for target in [&ssh, &local, &local] {
        session::set_bookmark(dir.path(), target.clone(), true).unwrap();
    }
    let bookmarks = session::bookmarks(dir.path()).unwrap();
    assert_eq!(bookmarks, [ssh.clone(), local.clone()]);
    let restored = SavedSession::read(&window).unwrap();
    assert_eq!(restored.open_sidebars, std::slice::from_ref(&ssh));
    assert_eq!(restored.tabs[0].target(&ssh), local);
    let draft = restored
        .closed
        .iter()
        .find(|tab| tab.target(&local) == bookmarks[0] && tab.selected)
        .unwrap();
    assert_eq!(draft.draft, "draft-2");
    assert_eq!(
        session::set_bookmark(dir.path(), ssh, false).unwrap(),
        [local]
    );
}

#[test]
fn two_paths_to_the_same_folder_share_a_project_but_same_basename_is_not_enough() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("one/src");
    let b = dir.path().join("two/src");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let target = Target::local(a.clone());
    assert_eq!(target, Target::local(a.join("../src")));
    let other = Target::local(b);
    assert_ne!(target, other);
    assert_ne!(target, Target::Ssh("src".into()));
    let projects = [
        Project::new(1, target, false),
        Project::new(2, other, false),
    ];
    assert_eq!(projects[0].tab_label(&projects), "src · one");
    assert_eq!(projects[1].tab_label(&projects), "src · two");
}

#[test]
fn snapshots_map_only_visible_threads_after_reordering_projects_and_replacing_a_pane() {
    use super::panes::{Split, layout::Layout};
    let mut a = Project::new(1, Target::Local("/one".into()), false);
    let mut b = Project::new(2, Target::Local("/two".into()), false);
    let tabs = [
        attached(1, &a),
        attached(2, &b),
        attached(3, &a),
        attached(4, &a),
    ];
    a.select_pane(1);
    b.select_pane(2);
    a.panes.split(1, 3, Split::Right);
    a.select_pane(3);
    a.select_pane(4);
    a.select_pane(1);
    assert_eq!(a.panes.ids(), [1, 4]);
    let (_, active, trees) = Project::ordered_snapshot(&[b, a], &tabs, 1);
    assert_eq!(active, 1);
    let mut expected = Layout::Leaf(1);
    expected.split(1, 3, Split::Right);
    assert_eq!(trees, [expected]);
}
