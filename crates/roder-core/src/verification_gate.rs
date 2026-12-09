use std::collections::{BTreeMap, BTreeSet};

use roder_api::inference::RuntimeProfile;
use roder_api::transcript::ToolResultRecord;

pub(crate) const VERIFICATION_TOOL_NAME: &str = "verification_review";
/// Blocking prompts the gate may inject per turn. After this many the gate
/// stops blocking, so a model that keeps answering without verifying is not
/// re-prompted on every attempt.
pub(crate) const VERIFICATION_GATE_PROMPT_LIMIT: u32 = 2;
/// Entries listed per field of a blocking prompt; the rest are counted.
const LISTED_FILES: usize = 10;
const LISTED_EVIDENCE: usize = 3;
const LISTED_TESTS: usize = 2;
const LISTED_GAPS: usize = 10;
/// Characters of the original task quoted in a blocking prompt.
const TASK_CHARS: usize = 1_000;

#[derive(Debug, Clone)]
pub(crate) struct VerificationGateState {
    original_task: String,
    enabled: bool,
    required: bool,
    changed_files: BTreeSet<String>,
    pub(crate) tool_evidence: Vec<String>,
    /// Successful tool calls per tool name, for the bounded prompt summary.
    tool_counts: BTreeMap<String, usize>,
    pub(crate) tests_run: Vec<String>,
    completed: bool,
    pub(crate) open_gaps: Vec<String>,
    prompts_sent: u32,
}

impl VerificationGateState {
    pub(crate) fn new(original_task: String, profile: RuntimeProfile) -> Self {
        Self {
            original_task,
            enabled: profile == RuntimeProfile::Eval,
            required: false,
            changed_files: BTreeSet::new(),
            tool_evidence: Vec::new(),
            tool_counts: BTreeMap::new(),
            tests_run: Vec::new(),
            completed: false,
            open_gaps: Vec::new(),
            prompts_sent: 0,
        }
    }

    pub(crate) fn record_tool_result(&mut self, result: &ToolResultRecord) {
        let name = result.name.as_deref().unwrap_or_default();
        if name == VERIFICATION_TOOL_NAME {
            self.record_verification_result(result);
            return;
        }
        if is_code_change_tool(name) && !result.is_error {
            self.required = true;
            self.completed = false;
            if let Some(path) = result
                .display_payload
                .as_ref()
                .and_then(|payload| payload.get("path"))
                .and_then(serde_json::Value::as_str)
                .filter(|path| !path.trim().is_empty())
            {
                self.changed_files.insert(path.to_string());
            }
        }
        if name == "exec_command" && result.result.contains("test") {
            self.tests_run.push(trim_evidence(&result.result));
        }
        if !name.is_empty() && !result.is_error {
            self.tool_evidence
                .push(format!("{name}: {}", trim_evidence(&result.result)));
            *self.tool_counts.entry(name.to_string()).or_default() += 1;
        }
    }

    fn record_verification_result(&mut self, result: &ToolResultRecord) {
        if result.is_error {
            self.completed = false;
            self.open_gaps = vec![trim_evidence(&result.result)];
            return;
        }
        if result.result.starts_with("Verification completed") {
            self.completed = true;
            self.open_gaps.clear();
        } else if result.result.starts_with("Verification failed:") {
            self.completed = false;
            self.open_gaps = result
                .result
                .trim_start_matches("Verification failed:")
                .split(';')
                .map(str::trim)
                .filter(|gap| !gap.is_empty())
                .map(str::to_string)
                .collect();
        } else if result.result.starts_with("Verification skipped:") && !self.required {
            self.completed = true;
        }
    }

    /// Returns the next blocking prompt, or `None` when the gate is off,
    /// satisfied, or has already sent `VERIFICATION_GATE_PROMPT_LIMIT` prompts
    /// this turn. Every list is bounded: past a few entries it reports counts.
    pub(crate) fn next_blocking_prompt(&mut self) -> Option<String> {
        if !self.enabled
            || !self.required
            || self.completed
            || self.prompts_sent >= VERIFICATION_GATE_PROMPT_LIMIT
        {
            return None;
        }
        self.prompts_sent += 1;
        let changed_files = self.changed_files();
        Some(format!(
            "Verification gate blocked final completion (prompt {} of {VERIFICATION_GATE_PROMPT_LIMIT} this turn). Before answering, call `{VERIFICATION_TOOL_NAME}` with the original task, changed files, tool evidence, tests run, and any open gaps. If verification reports gaps, address them and call `{VERIFICATION_TOOL_NAME}` again before finalizing.\n\nOriginal task: {}\nChanged files: {}\nTool evidence: {}\nTests run: {}\nOpen gaps: {}",
            self.prompts_sent,
            quote_task(&self.original_task),
            list_first(&changed_files, LISTED_FILES),
            self.evidence_summary(),
            list_latest("commands", &self.tests_run, LISTED_TESTS),
            list_first(&self.open_gaps, LISTED_GAPS),
        ))
    }

    /// Successful tool calls counted per tool, plus the latest few entries.
    fn evidence_summary(&self) -> String {
        if self.tool_evidence.is_empty() {
            return "none".to_string();
        }
        let mut counts: Vec<(&String, &usize)> = self.tool_counts.iter().collect();
        counts.sort_by(|left, right| right.1.cmp(left.1).then(left.0.cmp(right.0)));
        let counts = counts
            .iter()
            .map(|(name, count)| format!("{name} {count}"))
            .collect::<Vec<_>>()
            .join(", ");
        let latest =
            &self.tool_evidence[self.tool_evidence.len().saturating_sub(LISTED_EVIDENCE)..];
        format!(
            "{} successful tool calls ({counts}); latest {}: {}",
            self.tool_evidence.len(),
            latest.len(),
            latest.join("; ")
        )
    }

    pub(crate) fn reason(&self) -> String {
        if self.open_gaps.is_empty() {
            "code_changes_without_verification".to_string()
        } else {
            "verification_gaps_remaining".to_string()
        }
    }

    pub(crate) fn changed_files(&self) -> Vec<String> {
        self.changed_files.iter().cloned().collect()
    }
}

fn is_code_change_tool(name: &str) -> bool {
    matches!(name, "write_file" | "edit" | "multi_edit" | "apply_patch")
}

fn trim_evidence(text: &str) -> String {
    const MAX: usize = 240;
    let text = text.trim().replace('\n', " ");
    if text.chars().count() <= MAX {
        text
    } else {
        format!("{}...", text.chars().take(MAX).collect::<String>())
    }
}

fn quote_task(task: &str) -> String {
    let total = task.chars().count();
    if total <= TASK_CHARS {
        return task.to_string();
    }
    let kept: String = task.chars().take(TASK_CHARS).collect();
    format!("{kept} [{} chars omitted]", total - TASK_CHARS)
}

/// The first `limit` values, then a count of the rest.
fn list_first(values: &[String], limit: usize) -> String {
    if values.is_empty() {
        return "none".to_string();
    }
    let listed = values[..values.len().min(limit)].join("; ");
    match values.len().saturating_sub(limit) {
        0 => listed,
        more => format!("{listed}; +{more} more"),
    }
}

/// The count, then the latest `limit` values.
fn list_latest(label: &str, values: &[String], limit: usize) -> String {
    if values.is_empty() {
        return "none".to_string();
    }
    let latest = &values[values.len().saturating_sub(limit)..];
    if latest.len() == values.len() {
        return latest.join("; ");
    }
    format!(
        "{} {label}, latest {}: {}",
        values.len(),
        latest.len(),
        latest.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TASK: &str =
        "Fix the failing parser tests in crates/parser and make sure cargo test passes.";

    fn tool(id: usize, name: &str, text: String, path: Option<String>) -> ToolResultRecord {
        ToolResultRecord {
            id: format!("call-{id}"),
            name: Some(name.to_string()),
            result: text,
            display_payload: path.map(|path| serde_json::json!({ "path": path })),
            is_error: false,
        }
    }

    /// One call of the scripted 200-call eval turn: an edit every fifth call,
    /// a test run every fourth, a build otherwise.
    fn scripted_result(index: usize) -> ToolResultRecord {
        if index.is_multiple_of(5) {
            let path = format!("crates/parser/src/file_{}.rs", index % 7);
            tool(
                index,
                "apply_patch",
                format!("Success. Updated the following files:\nM {path}"),
                Some(path),
            )
        } else if index.is_multiple_of(4) {
            let cases = "test parser::tests::case ... ok\n".repeat(12);
            let text = format!("running 12 tests\n{cases}test result: ok. 12 passed; 0 failed");
            tool(index, "exec_command", text, None)
        } else {
            let warnings =
                "warning: unused variable `x` --> crates/parser/src/lib.rs:12:9\n".repeat(6);
            let text = format!("   Compiling parser v0.1.0\n{warnings}    Finished dev profile");
            tool(index, "exec_command", text, None)
        }
    }

    /// Runs the scripted turn, trying to finish after every tenth call, and
    /// returns the blocking prompts the gate injected.
    fn scripted_eval_turn(calls: usize) -> Vec<String> {
        let mut gate = VerificationGateState::new(TASK.to_string(), RuntimeProfile::Eval);
        let mut prompts = Vec::new();
        for index in 1..=calls {
            gate.record_tool_result(&scripted_result(index));
            if index.is_multiple_of(10)
                && let Some(prompt) = gate.next_blocking_prompt()
            {
                prompts.push(prompt);
            }
        }
        prompts
    }

    #[test]
    fn scripted_200_call_turn_injects_at_most_two_bounded_prompts() {
        let prompts = scripted_eval_turn(200);
        assert_eq!(prompts.len(), VERIFICATION_GATE_PROMPT_LIMIT as usize);
        assert!(prompts[0].contains("(prompt 1 of 2 this turn)"));
        assert!(prompts[1].contains("(prompt 2 of 2 this turn)"));
        // Before the cap and summaries: 20 prompts, 584,659 bytes (155,968
        // o200k tokens), the last one 55,143 bytes after 200 calls.
        let total: usize = prompts.iter().map(String::len).sum();
        assert!(total < 4_000, "gate prompts used {total} bytes");
    }

    #[test]
    fn prompt_size_does_not_grow_with_tool_calls() {
        let mut short = VerificationGateState::new(TASK.to_string(), RuntimeProfile::Eval);
        let mut long = VerificationGateState::new(TASK.to_string(), RuntimeProfile::Eval);
        for index in 1..=200 {
            short.record_tool_result(&scripted_result(index));
        }
        for index in 1..=2_000 {
            long.record_tool_result(&scripted_result(index));
        }
        let short = short.next_blocking_prompt().unwrap();
        let long = long.next_blocking_prompt().unwrap();
        // Ten times the calls: only the counts gain digits.
        assert!(
            long.len() <= short.len() + 8,
            "{} vs {}",
            long.len(),
            short.len()
        );
        assert!(long.contains("Tool evidence: 2000 successful tool calls (exec_command 1600, apply_patch 400); latest 3: "));
        assert!(long.contains("Tests run: 400 commands, latest 2: "));
    }

    #[test]
    fn long_lists_are_counted_past_their_limit() {
        let mut gate = VerificationGateState::new("x".repeat(1_500), RuntimeProfile::Eval);
        for index in 0..14 {
            let path = format!("src/file_{index:02}.rs");
            gate.record_tool_result(&tool(index, "write_file", "ok".into(), Some(path)));
        }
        let prompt = gate.next_blocking_prompt().unwrap();
        assert!(prompt.contains("src/file_09.rs; +4 more\n"));
        assert!(!prompt.contains("src/file_10.rs"));
        assert!(prompt.contains(" [500 chars omitted]\n"));
        assert!(prompt.contains("Tests run: none\n"));
        assert!(prompt.ends_with("Open gaps: none"));
    }

    #[test]
    fn gate_stops_blocking_after_the_limit_and_when_verified() {
        let mut gate = VerificationGateState::new(TASK.to_string(), RuntimeProfile::Eval);
        gate.record_tool_result(&scripted_result(5));
        assert!(gate.next_blocking_prompt().is_some());
        gate.record_tool_result(&tool(
            1,
            VERIFICATION_TOOL_NAME,
            "Verification completed".into(),
            None,
        ));
        assert!(gate.next_blocking_prompt().is_none());

        // A later edit re-arms the gate, within the same per-turn limit.
        gate.record_tool_result(&scripted_result(10));
        assert!(gate.next_blocking_prompt().is_some());
        assert!(gate.next_blocking_prompt().is_none());
    }

    #[test]
    fn gate_is_off_outside_the_eval_profile() {
        let mut gate = VerificationGateState::new(TASK.to_string(), RuntimeProfile::Interactive);
        gate.record_tool_result(&scripted_result(5));
        assert!(gate.next_blocking_prompt().is_none());
    }
}
