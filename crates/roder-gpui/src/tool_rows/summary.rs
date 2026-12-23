//! Generate the one-line activity label without exposing arguments or raw tool names.
use super::{NativeToolCall, ToolTimelineStatus};
use std::collections::HashSet;

pub(super) fn single(call: &NativeToolCall, nested: bool) -> String {
    use ToolTimelineStatus::*;
    // The diff headline describes the proposed changes, even when a patch
    // failed before touching a file. Keep the path, drop the success wording.
    if !call.diff.is_empty() && call.status != Completed {
        let target = call
            .title
            .rsplit_once(" (+")
            .map_or(call.title.as_str(), |(s, _)| s);
        for (past, action) in [
            ("Edited ", "Edit"),
            ("Added ", "Add"),
            ("Deleted ", "Delete"),
            ("Wrote ", "Write"),
        ] {
            if let Some(path) = target.strip_prefix(past) {
                return format!("{action} {path}");
            }
        }
    }
    if let Some(name) = call.integration_name() {
        if nested {
            return format!("{name} · {}", call.subject);
        }
        let verb = match call.status {
            Running => "Using",
            Completed => "Used",
            Failed => "Use",
        };
        return format!("{verb} {name} integration");
    }
    let title = match (call.title.as_str(), call.status) {
        ("Update plan", Running) => "Updating plan",
        ("Update plan", Completed) => "Updated plan",
        ("Read", Running) => "Reading",
        ("Read skill", Running) => "Reading skill",
        ("Search", Running) => "Searching",
        ("Run" | "Run commands", Running) => "Running",
        ("Write", Running) => "Writing",
        ("Edit", Running) => "Editing",
        ("List files", Running) => "Listing files",
        ("Search", Completed) => "Searched",
        ("List files", Completed) => "Listed files",
        ("Run" | "Run commands", Completed) => "Ran",
        ("Write", Completed) => "Wrote",
        ("Edit", Completed) => "Edited",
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
    let mut views = 0;
    let mut other = 0;
    // The disclosure has a separate failure badge. Never count an unsuccessful
    // operation towards a claim like "Made 2 edits".
    for call in calls
        .iter()
        .filter(|c| c.status == ToolTimelineStatus::Completed)
    {
        if let Some(name) = call.integration_name() {
            if integrations.insert(name) {
                parts.push(format!("Used {name} integration"));
            }
            continue;
        }
        match call.title.as_str() {
            "Viewed image" => views += 1,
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
        (views, "Viewed", "image"),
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
    if parts.is_empty() {
        "Tool calls".into()
    } else {
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(title: &str, subject: &str) -> NativeToolCall {
        NativeToolCall {
            name: title.into(),
            changes: Vec::new(),
            live_patch: None,
            id: "call".into(),
            title: title.into(),
            subject: subject.into(),
            input: String::new(),
            output: String::new(),
            status: ToolTimelineStatus::Completed,
            color: ratatui::style::Color::Reset,
            shell: matches!(title, "Read" | "Search" | "Run"),
            diff: Vec::new(),
        }
    }

    #[test]
    fn counts_viewed_images() {
        assert_eq!(
            group(&[call("Viewed image", ""), call("Viewed image", "")]),
            "Viewed 2 images"
        );
    }

    #[test]
    fn names_an_integration_once_and_counts_commands() {
        let mut calls = vec![
            call("GitHub integration", "Fetch commit"),
            call("GitHub integration", "List pull requests"),
            call("Run", "cargo test"),
        ];
        assert_eq!(single(&calls[0], false), "Used GitHub integration");
        assert_eq!(single(&calls[0], true), "GitHub · Fetch commit");
        assert_eq!(single(&calls[1], true), "GitHub · List pull requests");
        assert_eq!(group(&calls), "Used GitHub integration · Ran 1 command");
        calls.extend((1..10).map(|_| call("Run", "cargo test")));
        assert_eq!(group(&calls), "Used GitHub integration · Ran 10 commands");
    }

    #[test]
    fn classifies_shell_reads_and_searches_by_intent() {
        let mut calls = vec![call("Read", "README"), call("Read", "LICENSE")];
        assert_eq!(group(&calls), "Read 2 files");
        calls.push(call("Search", "editor"));
        assert_eq!(group(&calls), "Read 2 files · Searched 1 pattern");
        calls[2].status = ToolTimelineStatus::Running;
        assert_eq!(group(&calls), "Running tools · 3 calls");
    }

    #[test]
    fn failed_changes_are_never_claimed_as_completed() {
        let mut edit = call("Edited src/main.rs (+3 -2)", "");
        edit.diff
            .push(("src/main.rs".into(), ratatui::style::Color::Reset));
        edit.status = ToolTimelineStatus::Failed;
        assert_eq!(single(&edit, true), "Edit src/main.rs");
        assert_eq!(group(&[call("Read", "README"), edit]), "Read 1 file");
        let mut integration = call("GitHub integration", "Fetch commit");
        integration.status = ToolTimelineStatus::Failed;
        assert_eq!(group(&[integration]), "Tool calls");
    }

    #[test]
    fn squashes_newlines_in_a_command() {
        let shell = call("Run", "cargo\ntest   --lib");
        assert_eq!(single(&shell, false), "Ran cargo test --lib");
    }
}
