//! What is known about programs by name: setup, wrappers and labels.

use super::{UNNAMED, abbreviate, file_name};

/// Commands that prepare or narrate a script without inspecting anything.
pub(super) fn is_setup(name: &str) -> bool {
    matches!(
        name,
        "cd" | "pushd"
            | "popd"
            | "pwd"
            | "echo"
            | "printf"
            | "true"
            | "false"
            | ":"
            | "["
            | "[["
            | "test"
            | "set"
            | "setopt"
            | "shopt"
            | "export"
            | "unset"
            | "local"
            | "declare"
            | "read"
            | "shift"
            | "return"
            | "break"
            | "continue"
            | "exit"
            | "wait"
            | "umask"
            | "sleep"
            | "date"
            | "seq"
            | "basename"
            | "dirname"
            | "which"
            | "command"
            | "done"
            | "fi"
            | "}"
    )
}

/// The command that a wrapper such as `timeout 60` runs, and whether that
/// command gets its files from a pipe.
pub(super) fn wrapped<'a>(program: &str, args: &'a [String]) -> Option<(&'a [String], bool)> {
    let skip = |valued: &[&str]| {
        let mut index = 0;
        while let Some(arg) = args.get(index) {
            if valued.contains(&arg.as_str()) {
                index += 2;
            } else if arg.starts_with('-') {
                index += 1;
            } else {
                break;
            }
        }
        args.get(index..).filter(|rest| !rest.is_empty())
    };
    let inner = match program {
        "env" => skip(&["-u", "--unset"])?,
        "timeout" | "gtimeout" => skip(&["-k", "-s"])?.get(1..)?,
        "nohup" | "exec" | "builtin" => skip(&[])?,
        "command" if !args.first()?.starts_with('-') => args,
        "xargs" => return Some((skip(&["-n", "-I", "-P", "-L", "-d", "-J", "-s"])?, true)),
        "mise" if matches!(args.first()?.as_str(), "exec" | "x") => {
            args.get(args.iter().position(|arg| arg == "--")? + 1..)?
        }
        _ => return None,
    };
    (!inner.is_empty()).then_some((inner, false))
}

pub(super) fn after_git_options(args: &[String]) -> &[String] {
    let mut rest = args;
    loop {
        rest = match rest {
            [flag, _, rest @ ..] if flag == "-C" || flag == "-c" => rest,
            [flag, rest @ ..] if flag.starts_with('-') => rest,
            _ => return rest,
        };
    }
}

/// The program and a familiar subcommand. Other arguments stay out of the
/// label: they are rarely useful and may be sensitive.
pub(super) fn run_label(program: &str, args: &[String]) -> String {
    if !program
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "_-./+~".contains(ch))
        || matches!(program, "function" | "select")
    {
        return UNNAMED.into();
    }
    let name = file_name(program);
    let mut label = name.to_owned();
    let script = match name {
        "python" | "python3" | "node" | "ruby" | "bash" | "sh" | "zsh" | "tsx" | "deno" => {
            match args {
                [flag, module, ..] if flag == "-m" => Some(module.as_str()),
                _ => args.first().map(String::as_str),
            }
        }
        _ => None,
    };
    if let Some(script) = script.filter(|script| !script.starts_with(['-', '$', '<'])) {
        label.push(' ');
        label.push_str(&abbreviate(file_name(script), 38));
        return label;
    }
    let count = match name {
        "gh" | "aws" | "gcloud" | "npm" | "pnpm" | "yarn" | "bun" | "uv" => 2,
        "cargo" | "git" | "make" | "just" | "docker" | "kubectl" | "go" | "mise" | "brew"
        | "tmux" | "npx" | "bunx" | "xcrun" | "terraform" | "wrangler" | "cf" | "roder" => 1,
        _ => return label,
    };
    let mut args = args.iter().map(String::as_str);
    let mut taken = 0;
    while taken < count
        && let Some(arg) = args.next()
    {
        match arg {
            "-C" | "-c" | "-f" | "-R" | "--repo" | "--region" | "--profile" | "--filter"
            | "--dir" | "--prefix" | "--manifest-path" => {
                args.next();
            }
            _ if arg.starts_with(['-', '+']) || arg.contains('=') => {}
            _ if arg.len() <= 24
                && arg.starts_with(|ch: char| ch.is_ascii_alphabetic())
                && arg
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || "-_:".contains(ch)) =>
            {
                label.push(' ');
                label.push_str(arg);
                taken += 1;
                // Only these take another word that says more.
                if matches!(name, "npm" | "pnpm" | "yarn" | "bun" | "uv")
                    && !matches!(arg, "run" | "exec" | "dlx" | "pip" | "tool")
                {
                    break;
                }
            }
            _ => break,
        }
    }
    label
}
