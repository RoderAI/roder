//! Display-only recognition of common inspection commands. Never used for
//! execution, policy, or approvals; anything ambiguous stays a generic Run.

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ShellSummary {
    pub(super) action: &'static str,
    pub(super) detail: String,
}

pub(super) fn summarize(command: &str) -> ShellSummary {
    let Some(commands) = simple_commands(command.trim(), |_| {}) else {
        return summary("Run", "shell command");
    };
    let mut reads = Vec::new();
    let mut searches = Vec::new();
    let mut listing = Vec::new();
    let mut previous = None;
    for (piped, words) in &commands {
        let Some((program, args)) = words.split_first() else {
            return summary("Run", "shell command");
        };
        if *piped {
            match program.as_str() {
                "head" | "tail" if line_files(args) == Some(&[]) => continue,
                "sed" if let Some((range, [])) = sed_files(args) => {
                    if let Some(index) = previous
                        && !range.is_empty()
                    {
                        let path: &mut String = &mut reads[index];
                        path.push(':');
                        path.push_str(&range);
                    }
                    continue;
                }
                _ => return run_summary(&commands),
            }
        }
        previous = None;
        match program.as_str() {
            "rg" | "grep" => match find_args(args) {
                Some((Some(pattern), paths)) => searches.push((pattern, paths)),
                Some((None, paths)) => listing.push(paths),
                None => return run_summary(&commands),
            },
            "cat" | "head" | "tail" | "sed" => {
                let (range, files) = match program.as_str() {
                    "cat" => (None, args),
                    "head" | "tail" => match line_files(args) {
                        Some(files) => (None, files),
                        None => return run_summary(&commands),
                    },
                    _ => match sed_files(args) {
                        Some((range, files)) => (Some(range), files),
                        None => return run_summary(&commands),
                    },
                };
                let Some(files) = operands(files).filter(|files| !files.is_empty()) else {
                    return run_summary(&commands);
                };
                if files.len() == 1 && range.is_none() {
                    previous = Some(reads.len());
                }
                reads.extend(files.iter().map(|file| match &range {
                    Some(range) if !range.is_empty() => format!("{}:{range}", file_name(file)),
                    _ => file_name(file).to_owned(),
                }));
            }
            "ls" => {
                let start = args
                    .iter()
                    .take_while(|arg| {
                        arg.strip_prefix('-').is_some_and(|flags| {
                            !flags.is_empty() && flags.bytes().all(|b| b"alhdAF1".contains(&b))
                        })
                    })
                    .count();
                let Some(paths) = operands(&args[start..]) else {
                    return run_summary(&commands);
                };
                listing.push(paths.iter().map(String::as_str).collect());
            }
            _ => return run_summary(&commands),
        }
    }
    match (reads.is_empty(), searches.is_empty(), listing.is_empty()) {
        (false, true, true) => summary("Read", compact_list(reads.iter().map(String::as_str), 2)),
        (true, false, true) => {
            let (pattern, paths) = &searches[0];
            let scope = if paths.is_empty() {
                "workspace".to_owned()
            } else {
                compact_list(paths.iter().copied(), 1)
            };
            let mut detail = format!("“{}” in {scope}", abbreviate(pattern, 32));
            if searches.len() > 1 {
                detail.push_str(&format!(" · +{} more", searches.len() - 1));
            }
            summary("Search", detail)
        }
        (true, true, false) => {
            let paths = compact_list(listing.into_iter().flatten(), 2);
            summary(
                "List files",
                if paths.is_empty() { ".".into() } else { paths },
            )
        }
        _ => {
            let action = if searches.is_empty() {
                "Read & list"
            } else if reads.is_empty() {
                "Search & list"
            } else if listing.is_empty() {
                "Read & search"
            } else {
                "Inspect files"
            };
            summary(
                action,
                compact_list(
                    reads
                        .iter()
                        .map(String::as_str)
                        .chain(searches.iter().flat_map(|(_, paths)| {
                            paths
                                .iter()
                                .copied()
                                .chain(paths.is_empty().then_some("workspace"))
                        }))
                        .chain(listing.into_iter().flatten()),
                    2,
                ),
            )
        }
    }
}

fn summary(action: &'static str, detail: impl Into<String>) -> ShellSummary {
    ShellSummary {
        action,
        detail: detail.into(),
    }
}

fn run_summary(commands: &[(bool, Vec<String>)]) -> ShellSummary {
    let words = &commands[0].1;
    let program = &words[0];
    if !program
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "_-./".contains(ch))
        || matches!(
            program.as_str(),
            "if" | "then" | "for" | "while" | "case" | "function"
        )
    {
        return summary("Run", "shell command");
    }
    if commands.len() > 1 {
        return summary(
            "Run commands",
            compact_list(commands.iter().map(|(_, words)| file_name(&words[0])), 2),
        );
    }
    let name = file_name(program);
    // A familiar subcommand is useful; positional shell/script arguments aren't.
    let subcommand = match (name, words.get(1).map(String::as_str)) {
        ("cargo", Some("test" | "build" | "check" | "clippy" | "fmt" | "run"))
        | ("npm" | "pnpm" | "yarn", Some("test" | "build" | "run" | "install"))
        | ("git", Some("status" | "diff" | "log" | "show" | "branch" | "commit"))
        | ("make", Some("test" | "build" | "check" | "fmt" | "fmt-check" | "clippy")) => &words[1],
        _ => return summary("Run", name),
    };
    summary("Run", format!("{name} {subcommand}"))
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

fn operands(args: &[String]) -> Option<&[String]> {
    if let [flag, rest @ ..] = args
        && flag == "--"
    {
        return Some(rest);
    }
    args.iter().all(|arg| !arg.starts_with('-')).then_some(args)
}

fn line_files(args: &[String]) -> Option<&[String]> {
    let digits = |arg: &str| !arg.is_empty() && arg.bytes().all(|b| b.is_ascii_digit());
    match args {
        [flag, count, rest @ ..] if matches!(flag.as_str(), "-n" | "-c") && digits(count) => {
            operands(rest)
        }
        [flag, rest @ ..] if flag.strip_prefix('-').is_some_and(digits) => operands(rest),
        _ => operands(args),
    }
}

fn sed_files(args: &[String]) -> Option<(String, &[String])> {
    let [flag, script, files @ ..] = args else {
        return None;
    };
    if flag != "-n" {
        return None;
    }
    let range = script.strip_suffix('p')?;
    let number = |value: &str| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
    let range = if range.is_empty() || number(range) {
        range.to_string()
    } else {
        let (start, end) = range.split_once(',')?;
        if !number(start) || !number(end) {
            return None;
        }
        format!("{start}–{end}")
    };
    Some((range, operands(files)?))
}

type SearchArgs<'a> = (Option<&'a str>, Vec<&'a str>);

fn find_args(args: &[String]) -> Option<SearchArgs<'_>> {
    let mut words = args.iter().map(String::as_str);
    let mut pattern = None;
    let mut paths = Vec::new();
    let mut positional = false;
    let mut list = false;
    while let Some(arg) = words.next() {
        match arg {
            "--" if !positional => positional = true,
            "--files" if !positional && pattern.is_none() && paths.is_empty() => list = true,
            "-g" | "--glob" | "-t" | "--type" | "-T" | "--type-not" | "-m" | "--max-count"
            | "-A" | "-B" | "-C"
                if !positional =>
            {
                words.next()?;
            }
            "-e" | "--regexp" if !positional && !list && pattern.is_none() => {
                pattern = Some(words.next()?)
            }
            "--hidden" | "--no-ignore" | "--line-number" | "--fixed-strings" | "--ignore-case"
            | "--smart-case" | "--with-filename" | "--no-heading" | "--color=never"
                if !positional => {}
            _ if !positional && arg.starts_with('-') => {
                if !arg.strip_prefix('-').is_some_and(|flags| {
                    !flags.is_empty() && flags.bytes().all(|b| b"niSFHwlvcru".contains(&b))
                }) {
                    return None;
                }
            }
            _ if pattern.is_none() && !list => pattern = Some(arg),
            _ => paths.push(arg),
        }
    }
    (list || pattern.is_some()).then_some((pattern, paths))
}

// Lex only simple words and straight-line commands. Quoted metacharacters
// are part of a word; substitutions, redirections and grouping are opaque.
fn simple_commands(
    command: &str,
    mut command_end: impl FnMut(usize),
) -> Option<Vec<(bool, Vec<String>)>> {
    if command.len() > 8192 {
        return None;
    }
    let mut commands = Vec::new();
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quote = None;
    let mut piped = false;
    let mut awaiting_command = false;
    let mut chars = command.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        let mut separator = None;
        let mut operator_end = index + ch.len_utf8();
        match (quote, ch) {
            (Some(q), ch) if q == ch => quote = None,
            (Some('\''), _) => word.push(ch),
            (_, '$' | '`') => return None,
            (Some('"'), '\\') => {
                let (_, next) = chars.next()?;
                match next {
                    '\n' => {}
                    '"' | '\\' | '$' | '`' => word.push(next),
                    _ => {
                        word.push('\\');
                        word.push(next);
                    }
                }
            }
            (Some(_), _) => word.push(ch),
            (None, '\'' | '"') => {
                quote = Some(ch);
                in_word = true;
            }
            (None, '\\') => {
                let (_, next) = chars.next()?;
                if next != '\n' {
                    word.push(next);
                    in_word = true;
                }
            }
            (None, '<' | '>' | '(' | ')') => return None,
            (None, '#' | '{' | '}' | '!') if !in_word => return None,
            (None, '|' | '&' | ';' | '\n') => {
                let doubled =
                    matches!(ch, '|' | '&') && chars.next_if(|(_, next)| *next == ch).is_some();
                operator_end += usize::from(doubled);
                if ch == '&' && !doubled {
                    return None;
                }
                separator = Some(ch == '|' && !doubled);
                if ch == '\n' && awaiting_command && !in_word && words.is_empty() {
                    continue;
                }
                awaiting_command = doubled || separator == Some(true);
            }
            (None, ch) if ch.is_whitespace() => {}
            (None, _) => {
                word.push(ch);
                in_word = true;
            }
        }
        if quote.is_none() && (separator.is_some() || ch.is_whitespace() && ch != '\n') && in_word {
            words.push(std::mem::take(&mut word));
            in_word = false;
        }
        if let Some(next_pipe) = separator {
            if !words.is_empty() {
                commands.push((piped, std::mem::take(&mut words)));
                command_end(operator_end);
            } else if ch != '\n' {
                return None;
            } else {
                continue;
            }
            piped = next_pipe;
        }
    }
    if quote.is_some() || (awaiting_command && words.is_empty() && !in_word) {
        return None;
    }
    if in_word {
        words.push(word);
    }
    if !words.is_empty() {
        commands.push((piped, words));
    }
    (!commands.is_empty()).then_some(commands)
}

/// Split simple command chains without rewriting their syntax. Fall back to
/// the script's original lines for constructs the display lexer doesn't parse.
pub(in crate::app) fn command_display_lines(command: &str) -> Vec<&str> {
    let mut ends = Vec::new();
    // A script with its own line breaks already supplies its own layout.
    if command.contains('\n') || simple_commands(command, |end| ends.push(end)).is_none() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_common_reads_and_searches() {
        for (command, action, detail) in [
            (
                "rg -ni 'foo|bar' crates/tui -g '*.rs' | head -60",
                "Search",
                "“foo|bar” in crates/tui",
            ),
            (
                "sed -n '340,420p' crates/core/src/turn_driver.rs",
                "Read",
                "turn_driver.rs:340–420",
            ),
            (
                "head -n 20 'src/file with spaces.rs'",
                "Read",
                "file with spaces.rs",
            ),
            ("cat src/main.rs | sed -n '1,12p'", "Read", "main.rs:1–12"),
            ("rg --files crates/tui", "List files", "crates/tui"),
            ("rg -n -- '-test' ./src", "Search", "“-test” in ./src"),
            (
                "cat a.rs; sed -n '1,8p' b.rs; rg 'task' src | head -50",
                "Read & search",
                "a.rs, b.rs:1–8 +1 more",
            ),
            ("cat 'a; b.rs' &&\nhead -50 c.rs", "Read", "a; b.rs, c.rs"),
        ] {
            assert_eq!(summarize(command), summary(action, detail), "{command}");
        }
    }

    #[test]
    fn does_not_label_scripts_with_other_effects_as_reads() {
        for command in [
            "cat one > two",
            "sed -i 's/foo/bar/' config",
            "sed -n '1w out.txt' input.txt",
            "rg --pre ./script 'task' src",
            "rg \"$(cat test)\" src",
            "cat readme | tee copy",
            "cat one; rm two",
            "cat one &&",
            "cat 'unterminated",
        ] {
            assert!(summarize(command).action.starts_with("Run"), "{command}");
        }
        assert_eq!(
            summarize("cargo test -- --nocapture"),
            summary("Run", "cargo test")
        );
        assert_eq!(
            summarize("python3 -c 'print(1)'"),
            summary("Run", "python3")
        );
    }
}
