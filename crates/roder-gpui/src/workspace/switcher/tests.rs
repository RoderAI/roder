use super::{Choice, Page, Row, Switcher};

fn update(title: &str, enabled: bool) -> Row {
    (
        Choice::Update { enabled },
        title.into(),
        "Roder Flash".into(),
    )
}

#[test]
fn update_search_prioritizes_the_command_and_keeps_real_host_matches() {
    let mut switcher = Switcher {
        hosts: vec!["updates.example".into()],
        ..Default::default()
    };
    for query in [
        "upda",
        "update",
        "updates",
        "check for updates",
        "update flash",
    ] {
        switcher.replace(Some(0..switcher.query.len()), query);
        let mut rows = vec![(Choice::Tab(5), "Update Flash".into(), String::new())];
        switcher.add_actions(query, &mut rows, Some(update("Check for Updates…", true)));
        assert!(matches!(
            rows[switcher.selected].0,
            Choice::Update { enabled: true }
        ));
        assert!(matches!(rows[1].0, Choice::Tab(5)));
        assert!(
            !rows
                .iter()
                .any(|r| matches!(&r.0, Choice::Ssh(host) if host == query))
        );
        if query == "upda" {
            assert!(matches!(&rows[2].0, Choice::Ssh(host) if host == "updates.example"));
        }
    }
}

#[test]
fn update_search_tracks_checking_and_reload_and_respects_explicit_ssh() {
    let mut switcher = Switcher::default();
    switcher.replace(None, "update");
    for (title, enabled) in [
        ("Checking for Updates…", false),
        ("Reload Flash 1.2.3", true),
    ] {
        let mut rows = Vec::new();
        switcher.add_actions("update", &mut rows, Some(update(title, enabled)));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, title);
        assert_eq!(rows[0].0.enabled(), enabled);
    }
    switcher.open(Page::Ssh);
    switcher.replace(None, "update");
    let mut rows = Vec::new();
    switcher.add_actions(
        "update",
        &mut rows,
        Some(update("Check for Updates…", true)),
    );
    assert_eq!(rows.len(), 1);
    assert!(matches!(&rows[0].0, Choice::Ssh(host) if host == "update"));
}

#[test]
fn computer_use_setup_is_selected_by_name_without_displacing_other_commands() {
    let mut switcher = Switcher::default();
    for query in [
        "computer use",
        "permissions",
        "screen recording",
        "accessibility",
    ] {
        switcher.replace(Some(0..switcher.query.len()), query);
        let mut rows = Vec::new();
        switcher.add_actions(query, &mut rows, None);
        assert!(matches!(rows[0].0, Choice::ComputerUse), "{query}");
    }
    for query in ["acc", "chrome", "split"] {
        switcher.replace(Some(0..switcher.query.len()), query);
        let mut rows = Vec::new();
        switcher.add_actions(query, &mut rows, None);
        assert!(!matches!(rows[0].0, Choice::ComputerUse), "{query}");
    }
}

#[test]
fn split_search_lists_both_directions_without_guessing_an_ssh_host() {
    let mut switcher = Switcher::default();
    switcher.replace(None, "split");
    let mut rows = Vec::new();
    switcher.add_actions("split", &mut rows, None);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].1, "Split Right");
    assert_eq!(rows[1].1, "Split Down");
}
