//! Short names for shell commands in the timeline. Display only: never used for
//! execution, policy or approvals. A command that may change something is never
//! named as a read or a search.

use std::collections::BTreeMap;

mod arguments;
mod lexer;
mod programs;
#[cfg(test)]
mod tests;
mod variables;

use arguments::{Sed, operands};
use lexer::{Command, SUBSTITUTED, Script, is_keyword};
use programs::{after_git_options, is_setup, run_label, wrapped};
use variables::{mentions, substitute};

pub(super) const UNNAMED: &str = "shell command";
/// Loops over more files than this keep the variable's name.
const MAX_LOOP_VALUES: usize = 12;
const MAX_NESTING: usize = 3;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ShellSummary {
    pub(super) action: &'static str,
    pub(super) detail: String,
}

/// One thing a script does. Setup such as `cd` and `echo` has no step.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Read(String),
    Search { pattern: String, scope: Vec<String> },
    List(String),
    Write(String),
    Edit(String),
    Run(String),
}

pub(super) fn summarize(command: &str) -> ShellSummary {
    let Some(script) = lexer::lex(command.trim(), |_| {}) else {
        return summary("Run", UNNAMED);
    };
    let mut steps = Steps::default();
    steps.add_script(script, 0);
    steps.summary()
}

#[derive(Default)]
struct Steps {
    steps: Vec<Step>,
    /// Shell variables with known values, including `for` loops.
    variables: BTreeMap<String, Vec<String>>,
    /// The last `cd`, which is what a search without paths covers.
    directory: Option<String>,
    /// The step a following `| sed -n 1,20p` narrows down.
    narrowable: Option<usize>,
    /// Shown when a script only does setup.
    setup: Option<String>,
}

impl Steps {
    fn add_script(&mut self, script: Script, nesting: usize) {
        for command in script.commands {
            self.add_command(command, &script.functions, nesting);
        }
    }

    fn add_command(&mut self, command: Command, functions: &[String], nesting: usize) {
        let words = self.expand(&command.words);
        let mut words = words.as_slice();
        let mut piped = command.piped;
        loop {
            words = match words {
                [word, rest @ ..] if is_keyword(word) => rest,
                [word, rest @ ..] if self.assign(word) => rest,
                [word, rest @ ..] => match wrapped(word, rest) {
                    Some((inner, reads_input)) => {
                        piped |= reads_input;
                        inner
                    }
                    None => break,
                },
                [] => break,
            };
        }
        let outputs = command.outputs.iter().map(|path| display_name(path));
        let Some((program, args)) = words.split_first() else {
            self.steps.extend(outputs.map(Step::Write));
            return;
        };
        let name = file_name(program);
        if functions.contains(program) {
            return;
        }
        if let ("bash" | "sh" | "zsh", [flag, inner, ..]) = (name, args)
            && flag.starts_with('-')
            && flag.ends_with('c')
            && nesting < MAX_NESTING
            && let Some(script) = lexer::lex(inner, |_| {})
        {
            return self.add_script(script, nesting + 1);
        }
        if name == "for" {
            if let [variable, keyword, values @ ..] = args
                && keyword == "in"
                && values.len() <= MAX_LOOP_VALUES
                && !values.iter().any(|value| value.contains(SUBSTITUTED))
            {
                self.variables.insert(variable.clone(), values.to_vec());
            }
            return;
        }
        let narrowable = self.narrowable.take();
        let before = self.steps.len();
        let known = if is_setup(name) {
            if name == "cd" {
                self.directory = args.last().map(|path| display_name(path));
            }
            if !matches!(name, "cd" | "set" | "export" | "echo" | "[" | "[[")
                || self.setup.is_none()
            {
                self.setup = Some(name.to_owned());
            }
            true
        } else {
            self.inspect(name, args, &command.inputs, piped, narrowable)
        };
        if !known {
            self.steps.push(Step::Run(run_label(program, args)));
        } else if command.outputs.is_empty() {
            return;
        } else {
            // `cat a > b` is about `b`.
            self.steps.truncate(before);
            self.steps.extend(outputs.map(Step::Write));
        }
        self.narrowable = None;
    }

    /// Returns false for a command that may do more than print.
    fn inspect(
        &mut self,
        name: &str,
        args: &[String],
        inputs: &[String],
        piped: bool,
        narrowable: Option<usize>,
    ) -> bool {
        let inputs = inputs.iter().map(String::as_str);
        match name {
            "cat" | "nl" | "tac" | "less" | "more" | "bat" | "head" | "tail" => {
                let valued: &[&str] = match name {
                    "head" | "tail" => &["-n", "-c", "--lines", "--bytes"],
                    _ => &[],
                };
                let mut files = operands(args, valued);
                files.retain(|file| *file != "-" && !file.starts_with('+'));
                files.extend(inputs);
                self.read(files, None, piped)
            }
            "sed" => match arguments::sed(args) {
                Some(Sed::Edit(files)) => {
                    if files.is_empty() {
                        return false;
                    }
                    let files = files.into_iter().map(display_name);
                    self.steps.extend(files.map(Step::Edit));
                    true
                }
                Some(Sed::Print { range, mut files }) => {
                    files.extend(inputs);
                    if files.is_empty()
                        && let Some(range) = &range
                        && let Some(Step::Read(file)) =
                            narrowable.and_then(|index| self.steps.get_mut(index))
                    {
                        file.push(':');
                        file.push_str(range);
                    }
                    self.read(files, range, piped)
                }
                None => false,
            },
            "jq" => {
                let mut files = operands(args, &["--indent"]);
                if args
                    .iter()
                    .any(|arg| arg.starts_with("--arg") || arg.starts_with("--slurpf"))
                {
                    files.clear();
                } else if !files.is_empty() {
                    files.remove(0);
                }
                files.extend(inputs);
                self.read(files, None, piped)
            }
            "awk" if arguments::awk_only_prints(args) => {
                let mut files = operands(args, &["-F", "-v"]);
                if !files.is_empty() {
                    files.remove(0);
                }
                files.extend(inputs);
                self.read(files, None, piped)
            }
            "rg" | "grep" | "egrep" | "fgrep" => {
                let Some(mut search) = arguments::search(name, args) else {
                    return false;
                };
                search.paths.retain(|path| *path != "-");
                search.paths.extend(inputs);
                if piped && search.paths.is_empty() {
                    return true;
                }
                match search.pattern {
                    Some(pattern) => self.search(pattern, search.paths),
                    None => self.list(search.paths),
                }
                true
            }
            "ls" | "tree" | "du" | "stat" | "file" | "wc" => {
                let valued: &[&str] = match name {
                    "tree" => &["-L", "-I", "-P"],
                    "du" => &["-d"],
                    "stat" => &["-f", "-c", "-t"],
                    _ => &[],
                };
                let mut paths = operands(args, valued);
                paths.extend(inputs);
                if !(paths.is_empty() && (piped || name == "wc")) {
                    self.list(paths);
                }
                true
            }
            "find" => {
                if args.iter().any(|arg| {
                    ["-exec", "-ok", "-delete", "-fprint", "-fls"]
                        .iter()
                        .any(|action| arg.starts_with(action))
                }) {
                    return false;
                }
                let paths = args
                    .iter()
                    .map(String::as_str)
                    .take_while(|arg| !arg.starts_with(['-', '(', '!']))
                    .collect();
                self.list(paths);
                true
            }
            "git" => self.inspect_git(args),
            // Filters: they only reshape the output of the step before.
            "sort" | "uniq" | "cut" | "tr" | "column" | "paste" | "rev" | "fold" | "fmt"
            | "strings" => piped && !args.iter().any(|arg| arg.starts_with("-o")),
            "tee" => {
                let files = operands(args, &[]);
                let files = files.into_iter().filter(|file| !file.starts_with("/dev/"));
                self.steps.extend(files.map(display_name).map(Step::Write));
                true
            }
            "xargs" => piped,
            _ => false,
        }
    }

    fn inspect_git(&mut self, args: &[String]) -> bool {
        let args = after_git_options(args);
        let Some((subcommand, args)) = args.split_first() else {
            return false;
        };
        match subcommand.as_str() {
            "show" => {
                // `git show <commit>:<path>` prints a file.
                let files = operands(args, &[]);
                let paths = files
                    .iter()
                    .filter_map(|file| file.split_once(':'))
                    .map(|(_, path)| path)
                    .filter(|path| !path.is_empty())
                    .collect::<Vec<_>>();
                !paths.is_empty() && paths.len() == files.len() && self.read(paths, None, false)
            }
            "grep" => {
                let args = args.split(|arg| arg == "--").next().unwrap_or_default();
                let Some(search) = arguments::search("grep", args) else {
                    return false;
                };
                // What follows the pattern is a commit, so the scope is the repository.
                if let Some(pattern) = search.pattern {
                    self.search(pattern, Vec::new());
                }
                true
            }
            _ => false,
        }
    }

    fn read(&mut self, files: Vec<&str>, range: Option<String>, piped: bool) -> bool {
        if files.is_empty() {
            // Without a file it is a filter, or prints a heredoc.
            return true;
        }
        if files.len() == 1 && range.is_none() && !piped {
            self.narrowable = Some(self.steps.len());
        }
        self.steps.extend(files.into_iter().map(|file| {
            let file = display_name(file);
            Step::Read(match &range {
                Some(range) => format!("{file}:{range}"),
                None => file,
            })
        }));
        true
    }

    fn search(&mut self, pattern: &str, paths: Vec<&str>) {
        let scope = if paths.is_empty() {
            vec![self.directory.clone().unwrap_or("workspace".into())]
        } else {
            paths.into_iter().map(display_path).collect()
        };
        self.steps.push(Step::Search {
            pattern: format!("“{}”", abbreviate(pattern, 32)),
            scope,
        });
    }

    fn list(&mut self, paths: Vec<&str>) {
        if paths.is_empty() {
            let here = self.directory.clone().unwrap_or(".".into());
            self.steps.push(Step::List(here));
        } else {
            self.steps
                .extend(paths.into_iter().map(display_path).map(Step::List));
        }
    }

    /// Records `NAME=value` and returns whether `word` was one.
    fn assign(&mut self, word: &str) -> bool {
        let Some((name, value)) = word.split_once('=') else {
            return false;
        };
        let valid = !name.is_empty()
            && !name.starts_with(|ch: char| ch.is_ascii_digit())
            && name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        if valid {
            if value.contains(SUBSTITUTED) {
                self.variables.remove(name);
            } else {
                self.variables.insert(name.into(), vec![value.into()]);
            }
        }
        valid
    }

    /// Replaces known variables, repeating a word for each value of a loop.
    fn expand(&self, words: &[String]) -> Vec<String> {
        let mut expanded = Vec::with_capacity(words.len());
        for word in words {
            let mut values = vec![word.clone()];
            if word.contains('$') {
                for (name, replacements) in &self.variables {
                    if !values.iter().any(|value| mentions(value, name)) {
                        continue;
                    }
                    values = values
                        .iter()
                        .flat_map(|value| {
                            replacements.iter().map(|new| substitute(value, name, new))
                        })
                        .take(MAX_LOOP_VALUES)
                        .collect();
                }
            }
            expanded.extend(values);
        }
        expanded
    }

    fn summary(self) -> ShellSummary {
        let changes = |step: &Step| matches!(step, Step::Write(_) | Step::Edit(_) | Step::Run(_));
        if self.steps.is_empty() {
            return summary("Run", self.setup.unwrap_or(UNNAMED.into()));
        }
        if !self.steps.iter().any(changes) {
            return inspection_summary(&self.steps);
        }
        if self.steps.iter().all(|step| matches!(step, Step::Write(_))) {
            return summary(
                "Write",
                compact_list(self.steps.iter().map(Step::target), 2),
            );
        }
        if self.steps.iter().all(|step| matches!(step, Step::Edit(_))) {
            return summary("Edit", compact_list(self.steps.iter().map(Step::target), 2));
        }
        // Lead with what the script changes or runs, not what it looks at.
        let unnamed = |step: &&Step| matches!(step, Step::Run(label) if label == UNNAMED);
        let labels = self
            .steps
            .iter()
            .filter(|step| changes(step) && !unnamed(step))
            .chain(self.steps.iter().filter(unnamed))
            .chain(self.steps.iter().filter(|step| !changes(step)))
            .map(Step::label)
            .collect::<Vec<_>>();
        let single = labels.iter().all(|label| *label == labels[0]);
        summary(
            if single { "Run" } else { "Run commands" },
            compact_list(labels.iter().map(String::as_str), 3),
        )
    }
}

impl Step {
    fn target(&self) -> &str {
        match self {
            Self::Read(name)
            | Self::List(name)
            | Self::Write(name)
            | Self::Edit(name)
            | Self::Run(name)
            | Self::Search { pattern: name, .. } => name,
        }
    }

    /// Names the step in a list with others.
    fn label(&self) -> String {
        let verb = match self {
            Self::Read(_) => "read",
            Self::Search { .. } => "search",
            Self::List(_) => "list",
            Self::Write(_) => "write",
            Self::Edit(_) => "edit",
            Self::Run(label) => return label.clone(),
        };
        format!("{verb} {}", self.target())
    }
}

fn inspection_summary(steps: &[Step]) -> ShellSummary {
    let mut reads = Vec::new();
    let mut searches = Vec::new();
    let mut listing = Vec::new();
    for step in steps {
        match step {
            Step::Search { pattern, scope } => searches.push((pattern, scope)),
            Step::List(path) => listing.push(path.as_str()),
            step => reads.push(step.target()),
        }
    }
    let action = match (reads.is_empty(), searches.is_empty(), listing.is_empty()) {
        (_, true, true) => return summary("Read", compact_list(reads.into_iter(), 2)),
        (true, true, false) => return summary("List files", compact_list(listing.into_iter(), 2)),
        (true, false, true) => {
            let (pattern, scope) = searches[0];
            let scope = compact_list(scope.iter().map(String::as_str), 1);
            let mut detail = format!("{pattern} in {scope}");
            if searches.len() > 1 {
                detail.push_str(&format!(" · +{} more", searches.len() - 1));
            }
            return summary("Search", detail);
        }
        (false, true, false) => "Read & list",
        (true, false, false) => "Search & list",
        (false, false, true) => "Read & search",
        (false, false, false) => "Inspect files",
    };
    let scopes = searches.iter().flat_map(|(_, scope)| scope.iter());
    let names = reads
        .into_iter()
        .chain(scopes.map(String::as_str))
        .chain(listing);
    summary(action, compact_list(names, 2))
}

fn summary(action: &'static str, detail: impl Into<String>) -> ShellSummary {
    ShellSummary {
        action,
        detail: detail.into(),
    }
}

/// A path to show, unless its last part is only known when the script runs.
fn display_name(path: &str) -> String {
    let name = file_name(path);
    if name.starts_with('$') {
        "files".into()
    } else {
        name.into()
    }
}

fn display_path(path: &str) -> String {
    if path.contains('$') {
        display_name(path)
    } else {
        path.into()
    }
}

fn file_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or(path)
}

fn abbreviate(value: &str, max: usize) -> String {
    let mut chars = value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch });
    let mut short: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        short.push('…');
    }
    short
}

fn compact_list<'a>(values: impl Iterator<Item = &'a str>, max: usize) -> String {
    let mut shown = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for value in values {
        if seen.insert(value) && shown.len() < max {
            shown.push(abbreviate(value, 38));
        }
    }
    let mut label = shown.join(", ");
    if seen.len() > shown.len() {
        label.push_str(&format!(" +{} more", seen.len() - shown.len()));
    }
    label
}

/// Split simple command chains without rewriting their syntax. Fall back to
/// the script's original lines for constructs the display lexer doesn't parse.
pub(in crate::app) fn command_display_lines(command: &str) -> Vec<&str> {
    let mut ends = Vec::new();
    // A script with its own line breaks already supplies its own layout.
    if command.contains('\n') || lexer::lex(command, |end| ends.push(end)).is_none() {
        return command.lines().collect();
    }
    let mut start = 0;
    ends.push(command.len());
    ends.into_iter()
        .filter_map(|end| {
            let line = command[start..end].trim();
            start = end;
            (!line.is_empty()).then_some(line)
        })
        .collect()
}
