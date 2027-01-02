#[cfg(test)]
mod tests;

use roder_protocol::CommandDescriptor;

pub(super) fn add_terminal_commands(commands: &mut Vec<CommandDescriptor>) {
    for (name, description) in [
        ("threads", "Switch threads across projects."),
        ("workers", "Inspect project workers and checkpoints."),
        ("models", "Search providers, models and reasoning effort."),
        (
            "patches",
            "Inspect changes from the current or latest turn.",
        ),
        ("auth", "Sign in again or replace a provider API key."),
        (
            "side",
            "Ask about this conversation in a side chat while it keeps working.",
        ),
        ("btw", "Alias for /side."),
    ] {
        commands.retain(|command| command.name != name);
        commands.push(CommandDescriptor {
            name: name.into(),
            description: Some(description.into()),
            argument_hint: match name {
                "auth" => Some("[provider]".into()),
                "side" | "btw" => Some("[question]".into()),
                _ => None,
            },
            source: "built-in".into(),
            model: None,
            agent: None,
            has_shell_includes: false,
            has_url_includes: false,
            workflow: false,
        });
    }
    commands.sort_by(|a, b| a.name.cmp(&b.name));
}

pub(super) fn built_in_command_catalog() -> Vec<CommandDescriptor> {
    [
        (
            "init",
            "Create or refresh project instructions for this workspace.",
        ),
        ("clear", "Clear the visible conversation state."),
        ("copy", "Copy original response or code source with the keyboard."),
        (
            "compact",
            "Summarize the current thread and continue with a smaller context.",
        ),
        ("help", "Show available commands and common workflows."),
        (
            "fork",
            "Fork this conversation into a child thread backed by an isolated Git worktree (not a GitHub repo fork).",
        ),
        (
            "goal",
            "Inspect, set, pause, resume, edit, or clear the thread goal.",
        ),
        ("retry", "Resubmit the last user message."),
        ("model", "Show or change the active model."),
        ("backend", "Show or switch the active agent backend."),
        ("agents", "List configured subagents."),
        ("tasks", "Open the background task monitor."),
        ("ps", "Open the Roder-owned process monitor."),
        ("memory", "Inspect relevant project and user memory."),
        (
            "knowledge",
            "Browse and search the project knowledge base.",
        ),
        ("snapshot", "Create a scoped VCS snapshot."),
        (
            "review",
            "Review the working diff or a base branch and pick findings.",
        ),
        ("marketplace", "Manage plugin marketplaces."),
        (
            "plugin",
            "Preview, install, list, disable, or uninstall marketplace plugins.",
        ),
        ("remote", "Open the remote app-server pairing panel."),
        (
            "chrome",
            "Set up and control the Roder Chrome browser extension.",
        ),
        (
            "mcp",
            "Turn MCP servers on or off, sign in to them and see their tools.",
        ),
        ("voice", "Toggle voice dictation into the composer."),
        ("roadmap", "Open document-first roadmapping mode."),
        (
            "agent-swarm",
            "Toggle agent-swarm mode or run one task in swarm mode.",
        ),
        ("swarm", "Alias for /agent-swarm."),
        (
            "ultra",
            "Toggle ultra mode (proactive multi-agent) for any model.",
        ),
        ("deep-research", "Run a multi-agent deep research workflow."),
        ("workflow", "Run a saved workflow, or have one written for a task."),
        ("workflows", "Open workflow runs and controls."),
        ("webwright", "Inspect Webwright workspace progress."),
        ("webwright:run", "Run a one-shot Webwright browser task."),
        ("webwright:craft", "Craft a reusable Webwright CLI script."),
    ]
    .into_iter()
    .map(|(name, description)| {
        let argument_hint = match name {
            "retry" => Some("[discard]".to_string()),
            "model" => Some("[<backend>/<provider>/<model_id>]".to_string()),
            "backend" => Some(
                "[roder|codex|claude-code|pi|antigravity|<backend>/<provider>/<model_id>]"
                    .to_string(),
            ),
            "fork" => Some("<name> | status | remove <worktree-path>".to_string()),
            "goal" => Some("[pause|resume|edit|clear|<objective>]".to_string()),
            "snapshot" => Some("[path-or-message]".to_string()),
            "marketplace" => {
                Some("list|install-default|add|remove|refresh|search|show [args]".to_string())
            }
            "plugin" => {
                Some("preview|install|install-all|list|disable|uninstall [args]".to_string())
            }
            "ps" => Some("all|stop <id>|stop-all --confirm|<id>".to_string()),
            "review" => Some(
                "[--base <branch>] [--commit <sha>] [--uncommitted] [--publish <id>] [instructions]"
                    .to_string(),
            ),
            "knowledge" => Some("[list [kind]|search <text>|read <id>]".to_string()),
            "chrome" => Some("[status|enable|disable|reconnect|pair|panel]".to_string()),
            "mcp" => Some("[server]".to_string()),
            "voice" => Some("[hold|tap|off|status]".to_string()),
            "roadmap" => Some("[plan]".to_string()),
            "agent-swarm" | "swarm" => Some("[on|off|status|<prompt>]".to_string()),
            "ultra" => Some("[on|off|status|<prompt>]".to_string()),
            "deep-research" => Some("<question>".to_string()),
            "workflow" => Some("<name> [arguments] | <task>".to_string()),
            "workflows" => {
                Some("[list|<run-id>|pause|resume|stop|save|scripts]".to_string())
            }
            "webwright" => Some("[inspect|tail] <workspace>".to_string()),
            "webwright:run" => Some("<natural-language web task>".to_string()),
            "webwright:craft" => {
                Some("<natural-language web task with concrete values>".to_string())
            }
            _ => None,
        };
        CommandDescriptor {
            name: name.to_string(),
            description: Some(description.to_string()),
            argument_hint,
            source: "built-in".to_string(),
            model: None,
            agent: None,
            has_shell_includes: false,
            has_url_includes: false,
            workflow: false,
        }
    })
    .collect()
}

pub(super) fn with_local_commands(mut commands: Vec<CommandDescriptor>) -> Vec<CommandDescriptor> {
    for command in built_in_command_catalog() {
        match commands
            .iter_mut()
            .find(|existing| existing.name == command.name)
        {
            Some(existing) if is_pi_command(existing) => *existing = command,
            Some(_) => {}
            None => commands.push(command),
        }
    }
    commands.sort_by(|a, b| a.name.cmp(&b.name));
    commands
}

pub(super) fn is_pi_command(command: &CommandDescriptor) -> bool {
    matches!(
        command.source.as_str(),
        "pi:extension" | "pi:prompt" | "pi:skill"
    )
}

pub(super) fn add_pi_commands(commands: &mut Vec<CommandDescriptor>) {
    commands.retain(|command| {
        !matches!(
            command.name.as_str(),
            "branch"
                | "export"
                | "pi-automation"
                | "queue-clear"
                | "queue-mode"
                | "rename"
                | "stats"
        )
    });
    commands.extend(
        [
            (
                "branch",
                "Pick a Pi branch point or clone the conversation in the same workspace.",
                Some("[clone|saved-turn-id]"),
            ),
            (
                "export",
                "Save the Pi conversation as an HTML file.",
                Some("<file.html>"),
            ),
            (
                "pi-automation",
                "Show or change Pi's automatic compaction and retry.",
                Some("[compaction|retry on|off]"),
            ),
            (
                "queue-clear",
                "Recover pending Pi input without interrupting the active turn.",
                None,
            ),
            (
                "queue-mode",
                "Show or change Pi's native queue delivery modes.",
                Some("[steering|follow-up all|one-at-a-time]"),
            ),
            (
                "rename",
                "Change the Pi conversation's display name.",
                Some("<name>"),
            ),
            (
                "stats",
                "Show Pi's session usage and current context.",
                None,
            ),
        ]
        .into_iter()
        .map(|(name, description, argument_hint)| CommandDescriptor {
            name: name.into(),
            description: Some(description.into()),
            argument_hint: argument_hint.map(str::to_owned),
            source: "built-in".into(),
            model: None,
            agent: None,
            has_shell_includes: false,
            has_url_includes: false,
            workflow: false,
        }),
    );
    commands.sort_by(|a, b| a.name.cmp(&b.name));
}

pub(super) fn slash_query(input: &str) -> Option<&str> {
    let trimmed = input.trim_start();
    if !trimmed.starts_with('/') || trimmed.starts_with("//") {
        return None;
    }
    let query = trimmed.strip_prefix('/')?;
    if query.contains('\n') {
        return None;
    }
    Some(query)
}

pub(super) fn matching_commands<'a>(
    commands: &'a [CommandDescriptor],
    input: &str,
) -> Vec<&'a CommandDescriptor> {
    let Some(query) = slash_query(input) else {
        return Vec::new();
    };
    let token = query.split_whitespace().next().unwrap_or_default();
    commands
        .iter()
        .filter(|command| command.name.starts_with(token))
        .collect()
}

pub(super) fn should_show_menu(input: &str) -> bool {
    let Some(query) = slash_query(input) else {
        return false;
    };
    !query.contains(char::is_whitespace)
}

pub(super) fn command_invocation(
    input: &str,
    commands: &[CommandDescriptor],
) -> Option<(String, String)> {
    let query = slash_query(input)?;
    let mut parts = query.splitn(2, char::is_whitespace);
    let name = parts.next()?.trim();
    if name.is_empty() || !commands.iter().any(|command| command.name == name) {
        return None;
    }
    Some((
        name.to_string(),
        parts.next().unwrap_or_default().trim().to_string(),
    ))
}

pub(super) fn accepted_completion(
    input: &str,
    commands: &[CommandDescriptor],
    selected: usize,
) -> Option<String> {
    let matches = matching_commands(commands, input);
    let command = matches.get(selected.min(matches.len().saturating_sub(1)))?;
    Some(format!("/{} ", command.name))
}

pub(super) fn selected_invocation(
    input: &str,
    commands: &[CommandDescriptor],
    selected: usize,
) -> Option<(String, String)> {
    let matches = matching_commands(commands, input);
    let command = matches.get(selected.min(matches.len().saturating_sub(1)))?;
    Some((command.name.clone(), String::new()))
}

pub(super) fn help_text(commands: &[CommandDescriptor], claude_mode: bool) -> String {
    let mut lines = vec![
        "Slash commands:".to_string(),
        "/clear - Clear the visible conversation state.".to_string(),
        "/fork <name> | status | remove <worktree-path> - Fork this conversation into an isolated Git worktree (not a GitHub repo fork).".to_string(),
        "/goal [pause|resume|edit|clear|<objective>] - Manage the thread goal.".to_string(),
        "/retry - Resubmit the last user message.".to_string(),
        "/model [<backend>/<provider>/<model_id>] - Show or change the active model.".to_string(),
        "/backend [roder|codex|claude-code|pi|antigravity|<backend>/<provider>/<model_id>] - Show or switch the active agent backend.".to_string(),
        "/ps [all|stop <id>|stop-all --confirm] - Inspect and stop Roder-owned processes."
            .to_string(),
        "/snapshot [path-or-message] - Create a scoped VCS snapshot.".to_string(),
        "/review [--base <branch>] [--commit <sha>] [--publish <id>] [instructions] - Review a change read-only and pick findings to publish.".to_string(),
        "/marketplace <command> - Manage plugin marketplaces.".to_string(),
        "/plugin <command> - Manage marketplace plugin installs.".to_string(),
        "/voice [hold|tap|off|status] - Toggle voice dictation into the composer.".to_string(),
        "/agent-swarm [on|off|status|<prompt>] - Toggle agent-swarm mode or run one swarm task (alias: /swarm).".to_string(),
        "/ultra [on|off|status|<prompt>] - Toggle ultra mode (proactive multi-agent) for any model.".to_string(),
        "/deep-research <question> - Run a multi-agent deep research workflow.".to_string(),
        "/workflow <name> [arguments] | <task> - Run a saved workflow, or have one written for a task.".to_string(),
        "/webwright [inspect|tail] <workspace> - Inspect Webwright progress and artifacts."
            .to_string(),
        "/webwright:run <task> - Run a one-shot Webwright browser task.".to_string(),
        "/webwright:craft <task> - Craft a reusable Webwright CLI script.".to_string(),
    ];
    if !claude_mode {
        lines.extend([
            "/agents - List configured subagents.".to_string(),
            "/tasks - Open the background task monitor.".to_string(),
            "/workflows [list|<run-id>|pause|resume|stop|save|scripts] - Open workflow runs and controls.".to_string(),
        ]);
    }
    for command in commands {
        if claude_mode && super::claude_menu::native_command(&command.name).is_some() {
            let description = command
                .description
                .as_deref()
                .unwrap_or("Open Claude Code menu.");
            lines.push(format!("/{} - {description}", command.name));
            continue;
        }
        if matches!(
            command.name.as_str(),
            "clear"
                | "fork"
                | "goal"
                | "retry"
                | "model"
                | "backend"
                | "agents"
                | "tasks"
                | "ps"
                | "marketplace"
                | "plugin"
                | "snapshot"
                | "review"
                | "voice"
                | "agent-swarm"
                | "swarm"
                | "ultra"
                | "deep-research"
                | "workflow"
                | "workflows"
                | "webwright"
                | "webwright:run"
                | "webwright:craft"
        ) {
            continue;
        }
        let description = command.description.as_deref().unwrap_or("Run command.");
        lines.push(format!("/{} - {description}", command.name));
    }
    lines.join("\n")
}

pub(super) fn command_warning(command: &CommandDescriptor) -> Option<String> {
    if command.agent.is_some() {
        Some("uses subagent".to_string())
    } else if command.model.is_some() {
        Some("changes model".to_string())
    } else if command.has_shell_includes {
        Some("shell gated".to_string())
    } else if command.has_url_includes {
        Some("url gated".to_string())
    } else if command.source.starts_with("extension:") {
        Some(format!("extension command from {}", command.source))
    } else {
        None
    }
}
