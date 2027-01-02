use super::*;

#[test]
fn filters_commands_by_prefix() {
    let commands = sample_commands();
    let matches = matching_commands(&commands, "/re");
    assert_eq!(
        matches
            .iter()
            .map(|command| command.name.as_str())
            .collect::<Vec<_>>(),
        ["review", "refactor"]
    );
}

#[test]
fn copy_command_is_discoverable_and_invoked_without_expansion() {
    let commands = built_in_command_catalog();
    assert_eq!(
        matching_commands(&commands, "/cop")
            .into_iter()
            .map(|command| command.name.as_str())
            .collect::<Vec<_>>(),
        ["copy"]
    );
    assert_eq!(
        command_invocation("/copy", &commands),
        Some(("copy".to_owned(), String::new()))
    );
}

#[test]
fn tab_completion_inserts_command_name() {
    let commands = sample_commands();
    assert_eq!(
        accepted_completion("/he", &commands, 0).as_deref(),
        Some("/help ")
    );
}

#[test]
fn selected_invocation_runs_highlighted_command() {
    let commands = sample_commands();

    assert_eq!(
        selected_invocation("/r", &commands, 1),
        Some(("refactor".to_string(), String::new()))
    );
}

#[test]
fn help_text_lists_commands() {
    let help = help_text(&sample_commands(), false);

    assert!(help.contains("Slash commands:"));
    assert!(help.contains("/goal [pause|resume|edit|clear|<objective>] - Manage the thread goal."));
    assert!(help.contains("/retry - Resubmit the last user message."));
    assert!(help.contains("/snapshot [path-or-message] - Create a scoped VCS snapshot."));
    assert!(help.contains("/marketplace <command> - Manage plugin marketplaces."));
    assert!(help.contains("/plugin <command> - Manage marketplace plugin installs."));
    assert!(
        help.contains("/voice [hold|tap|off|status] - Toggle voice dictation into the composer.")
    );
    assert!(help.contains("/deep-research <question> - Run a multi-agent deep research workflow."));
    assert!(help.contains("/help - Run command."));
}

#[test]
fn built_in_catalog_contains_expected_slash_commands() {
    let commands = built_in_command_catalog();
    let names = commands
        .iter()
        .map(|command| command.name.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        names,
        [
            "init",
            "clear",
            "copy",
            "compact",
            "help",
            "fork",
            "goal",
            "retry",
            "model",
            "backend",
            "agents",
            "tasks",
            "ps",
            "memory",
            "knowledge",
            "snapshot",
            "review",
            "marketplace",
            "plugin",
            "remote",
            "chrome",
            "mcp",
            "voice",
            "roadmap",
            "agent-swarm",
            "swarm",
            "ultra",
            "deep-research",
            "workflow",
            "workflows",
            "webwright",
            "webwright:run",
            "webwright:craft"
        ]
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "goal")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("[pause|resume|edit|clear|<objective>]")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "snapshot")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("[path-or-message]")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "review")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("[--base <branch>] [--commit <sha>] [--uncommitted] [--publish <id>] [instructions]")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "marketplace")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("list|install-default|add|remove|refresh|search|show [args]")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "plugin")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("preview|install|install-all|list|disable|uninstall [args]")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "ps")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("all|stop <id>|stop-all --confirm|<id>")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "voice")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("[hold|tap|off|status]")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "roadmap")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("[plan]")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "deep-research")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("<question>")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "workflows")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("[list|<run-id>|pause|resume|stop|save|scripts]")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "webwright")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("[inspect|tail] <workspace>")
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command.name == "webwright:run")
            .and_then(|command| command.argument_hint.as_deref()),
        Some("<natural-language web task>")
    );
}

#[test]
fn local_commands_are_merged_into_server_catalog() {
    let merged = with_local_commands(vec![CommandDescriptor {
        name: "webwright:run".to_string(),
        description: None,
        argument_hint: None,
        source: "server".to_string(),
        model: None,
        agent: None,
        has_shell_includes: false,
        has_url_includes: false,
        workflow: false,
    }]);

    assert!(merged.iter().any(|command| command.name == "webwright"));
    assert_eq!(
        merged
            .iter()
            .filter(|command| command.name == "webwright:run")
            .count(),
        1
    );
}

#[test]
fn ps_is_visible_in_server_sorted_root_slash_menu() {
    let mut commands = built_in_command_catalog();
    commands.sort_by(|a, b| a.name.cmp(&b.name));
    let visible = matching_commands(&commands, "/")
        .into_iter()
        .take(super::super::MAX_VISIBLE_SLASH_COMMANDS)
        .map(|command| command.name.as_str())
        .collect::<Vec<_>>();

    assert!(
        visible.contains(&"ps"),
        "/ps should be visible when commands/list returns commands sorted by name; got {visible:?}"
    );
    assert!(
        visible.contains(&"agent-swarm"),
        "/agent-swarm should be visible when commands/list returns commands sorted by name; got {visible:?}"
    );
}

#[test]
fn menu_only_shows_while_typing_command_name() {
    assert!(should_show_menu("/"));
    assert!(should_show_menu("/he"));
    assert!(should_show_menu(" /he"));
    assert!(!should_show_menu("/help "));
    assert!(!should_show_menu("//not-command"));
}

#[test]
fn invocation_ignores_unknown_slash_and_paths() {
    let commands = sample_commands();
    assert_eq!(command_invocation("/missing arg", &commands), None);
    assert_eq!(command_invocation("/Users/pz/file", &commands), None);
    assert_eq!(
        command_invocation("/review api", &commands),
        Some(("review".to_string(), "api".to_string()))
    );
}

#[test]
fn extension_commands_show_warning() {
    let warning = command_warning(&CommandDescriptor {
        name: "ext.lint.review".to_string(),
        description: None,
        argument_hint: None,
        source: "extension:lint".to_string(),
        model: None,
        agent: None,
        has_shell_includes: false,
        has_url_includes: false,
        workflow: false,
    })
    .unwrap();
    assert!(warning.contains("extension:lint"));
}

#[test]
fn gated_commands_show_warning() {
    let warning = command_warning(&CommandDescriptor {
        name: "review".to_string(),
        description: None,
        argument_hint: None,
        source: "workspace".to_string(),
        model: None,
        agent: None,
        has_shell_includes: true,
        has_url_includes: false,
        workflow: false,
    })
    .unwrap();
    assert_eq!(warning, "shell gated");
}

fn sample_commands() -> Vec<CommandDescriptor> {
    vec![
        CommandDescriptor {
            name: "review".to_string(),
            description: Some("Review code".to_string()),
            argument_hint: Some("[area]".to_string()),
            source: "workspace".to_string(),
            model: None,
            agent: None,
            has_shell_includes: false,
            has_url_includes: false,
            workflow: false,
        },
        CommandDescriptor {
            name: "refactor".to_string(),
            description: None,
            argument_hint: None,
            source: "user".to_string(),
            model: None,
            agent: None,
            has_shell_includes: false,
            has_url_includes: false,
            workflow: false,
        },
        CommandDescriptor {
            name: "help".to_string(),
            description: None,
            argument_hint: None,
            source: "built-in".to_string(),
            model: None,
            agent: None,
            has_shell_includes: false,
            has_url_includes: false,
            workflow: false,
        },
    ]
}
