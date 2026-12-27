//! What is known about programs by name: setup and wrappers.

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
