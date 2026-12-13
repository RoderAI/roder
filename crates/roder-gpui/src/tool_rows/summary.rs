//! Generate the one-line activity label without exposing arguments or raw tool names.
use super::{NativeToolCall, ToolTimelineStatus};
use std::collections::HashSet;

fn integration(name: &str) -> Option<(String, &str)> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    if server.is_empty() || tool.is_empty() {
        return None;
    }
    let (server, tool) = match (server, tool.strip_prefix("github_")) {
        ("codex_apps", Some(action)) => ("github", action),
        _ => (server, tool),
    };
    let name = match server.to_ascii_lowercase().as_str() {
        "github" => "GitHub".into(),
        "gitlab" => "GitLab".into(),
        _ => server
            .split(['-', '_'])
            .filter(|s| !s.is_empty())
            .map(|word| {
                let mut chars = word.chars();
                let first = chars.next().unwrap();
                format!("{}{}", first.to_uppercase(), chars.as_str())
            })
            .collect::<Vec<_>>()
            .join(" "),
    };
    Some((name, tool))
}

pub(super) fn single(call: &NativeToolCall, nested: bool) -> String {
    use ToolTimelineStatus::*;
    if let Some((name, tool)) = integration(&call.name) {
        if nested {
            let action = tool.replace(['_', '-'], " ");
            let mut chars = action.chars();
            if let Some(first) = chars.next() {
                return format!("{name} · {}{}", first.to_uppercase(), chars.as_str());
            }
        }
        let verb = match call.status {
            Running => "Using",
            Completed => "Used",
            Failed => "Use",
        };
        return format!("{verb} {name} integration");
    }
    let title = match (call.title.as_str(), call.status) {
        ("Read", Running) => "Reading",
        ("Read skill", Running) => "Reading skill",
        ("Search", Running) => "Searching",
        ("Run", Running) => "Running",
        ("List files", Running) => "Listing files",
        ("Search", Completed) => "Searched",
        ("List files", Completed) => "Listed files",
        ("Run", Completed) => "Ran",
        _ => call.title.as_str(),
    };
    [title, &call.subject]
        .into_iter()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn group(calls: &[NativeToolCall]) -> String {
    if calls
        .iter()
        .any(|c| c.status == ToolTimelineStatus::Running)
    {
        return format!("Running tools · {} calls", calls.len());
    }

    let mut parts = Vec::new();
    let mut integrations = HashSet::new();
    let mut reads = 0;
    let mut skills = 0;
    let mut searches = 0;
    let mut listings = 0;
    let mut commands = 0;
    let mut changes = 0;
    let mut other = 0;
    for call in calls {
        if let Some((name, _)) = integration(&call.name) {
            if integrations.insert(name.clone()) {
                parts.push(format!("Used {name} integration"));
            }
            continue;
        }
        match call.title.as_str() {
            "Read" => reads += 1,
            "Read skill" => skills += 1,
            "Search" => searches += 1,
            "List files" => listings += 1,
            _ if !call.diff.is_empty() => changes += 1,
            _ if call.shell => commands += 1,
            _ => other += 1,
        }
    }
    for (count, verb, noun) in [
        (commands, "Ran", "command"),
        (reads, "Read", "file"),
        (skills, "Read", "skill"),
        (searches, "Searched", "pattern"),
        (listings, "Listed", "folder"),
        (changes, "Made", "edit"),
        (other, "Used", "tool"),
    ] {
        if count > 0 {
            let plural = if count == 1 { "" } else { "s" };
            parts.push(format!("{verb} {count} {noun}{plural}"));
        }
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(name: &str, title: &str) -> NativeToolCall {
        NativeToolCall {
            id: "call".into(),
            name: name.into(),
            title: title.into(),
            subject: String::new(),
            input: String::new(),
            output: String::new(),
            status: ToolTimelineStatus::Completed,
            color: ratatui::style::Color::Reset,
            shell: name == "shell",
            diff: Vec::new(),
        }
    }

    #[test]
    fn names_an_integration_once_and_counts_commands() {
        let mut calls = vec![
            call("mcp__github__fetch_commit", "Mcp Github Fetch Commit"),
            call(
                "mcp__github__list_pull_requests",
                "Mcp Github List Pull Requests",
            ),
            call("shell", "Run"),
        ];
        assert_eq!(single(&calls[0], false), "Used GitHub integration");
        assert_eq!(single(&calls[0], true), "GitHub · Fetch commit");
        assert_eq!(single(&calls[1], true), "GitHub · List pull requests");
        assert_eq!(group(&calls), "Used GitHub integration · Ran 1 command");
        calls.extend((1..10).map(|_| call("shell", "Run")));
        assert_eq!(group(&calls), "Used GitHub integration · Ran 10 commands");
    }

    #[test]
    fn classifies_shell_reads_and_searches_by_intent() {
        let mut calls = vec![call("shell", "Read"), call("read_file", "Read")];
        assert_eq!(group(&calls), "Read 2 files");
        calls.push(call("shell", "Search"));
        assert_eq!(group(&calls), "Read 2 files · Searched 1 pattern");
        calls[2].status = ToolTimelineStatus::Running;
        assert_eq!(group(&calls), "Running tools · 3 calls");
    }

    #[test]
    fn keeps_multiword_server_names_and_squashes_newlines() {
        assert_eq!(
            integration("mcp__google_drive__find"),
            Some(("Google Drive".into(), "find"))
        );
        assert_eq!(
            integration("mcp__codex_apps__github_list_checks"),
            Some(("GitHub".into(), "list_checks"))
        );
        let mut shell = call("shell", "Run");
        shell.subject = "cargo\ntest   --lib".into();
        assert_eq!(single(&shell, false), "Ran cargo test --lib");
    }
}
