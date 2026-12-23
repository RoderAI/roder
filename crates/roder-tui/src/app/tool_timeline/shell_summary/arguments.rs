//! Reads the arguments of common inspection commands. `None` means the command
//! may do more than print, or is not understood.

/// Arguments that are not flags. `valued` flags consume the next argument.
pub(super) fn operands<'a>(args: &'a [String], valued: &[&str]) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        if arg == "--" {
            found.extend(args);
            break;
        } else if valued.contains(&arg) {
            args.next();
        } else if !arg.starts_with('-') && !arg.is_empty() {
            found.push(arg);
        }
    }
    found
}

pub(super) enum Sed<'a> {
    Edit(Vec<&'a str>),
    Print {
        /// Set when the script only selects lines by number.
        range: Option<String>,
        files: Vec<&'a str>,
    },
}

pub(super) fn sed(args: &[String]) -> Option<Sed<'_>> {
    let mut scripts = Vec::new();
    let mut files = Vec::new();
    let mut in_place = false;
    let mut args = args.iter().map(String::as_str).peekable();
    while let Some(arg) = args.next() {
        match arg {
            "--" => {
                files.extend(args);
                break;
            }
            "-e" | "--expression" => scripts.push(args.next()?),
            _ if arg.starts_with("--in-place") || arg.starts_with("-i") => {
                in_place = true;
                // BSD sed takes the backup suffix as its own argument.
                args.next_if_eq(&"");
            }
            "--quiet" | "--silent" | "--regexp-extended" => {}
            _ if arg.len() > 1 && arg.starts_with('-') => {
                let flags = &arg[1..];
                if !flags.bytes().all(|flag| b"nErsuze".contains(&flag)) {
                    return None;
                }
                if flags.ends_with('e') {
                    scripts.push(args.next()?);
                }
            }
            _ => files.push(arg),
        }
    }
    if scripts.is_empty() {
        if files.is_empty() {
            return None;
        }
        scripts.push(files.remove(0));
    }
    if !scripts.iter().all(|script| only_prints(script)) {
        return None;
    }
    Some(if in_place {
        Sed::Edit(files)
    } else {
        Sed::Print {
            range: line_ranges(&scripts),
            files,
        }
    })
}

/// `10,20p;30p` becomes `10–20,30`, and longer lists are cut to the first.
fn line_ranges(scripts: &[&str]) -> Option<String> {
    let number = |value: &str| match value.trim() {
        "$" => Some("end".to_owned()),
        value if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
            Some(value.to_owned())
        }
        _ => None,
    };
    let mut ranges = Vec::new();
    for part in scripts.iter().flat_map(|script| script.split([';', '\n'])) {
        let part = part.trim();
        if part.is_empty()
            || part
                .strip_suffix('q')
                .is_some_and(|at| number(at).is_some())
        {
            continue;
        }
        let lines = part.strip_suffix('p')?;
        ranges.push(match lines.split_once(',') {
            Some((start, end)) => format!("{}–{}", number(start)?, number(end)?),
            None => number(lines)?,
        });
    }
    match ranges.as_slice() {
        [] => None,
        [first, _, _, ..] => Some(format!("{first}…")),
        _ => Some(ranges.join(",")),
    }
}

/// True unless a sed script could write a file or run a command.
fn only_prints(script: &str) -> bool {
    fn delimited(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, end: char) -> bool {
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                chars.next();
            } else if ch == end {
                return true;
            }
        }
        false
    }
    let mut chars = script.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '/' => {
                if !delimited(&mut chars, '/') {
                    return false;
                }
            }
            's' | 'y' => {
                let Some(end) = chars.next() else {
                    return false;
                };
                if !delimited(&mut chars, end) || !delimited(&mut chars, end) {
                    return false;
                }
                while chars
                    .next_if(|flag| "gpiIm0123456789".contains(*flag))
                    .is_some()
                {}
                if chars
                    .peek()
                    .is_some_and(|next| !next.is_whitespace() && !";}".contains(*next))
                {
                    return false;
                }
            }
            'p'
            | 'd'
            | 'q'
            | '='
            | 'n'
            | 'N'
            | 'P'
            | 'D'
            | 'h'
            | 'H'
            | 'g'
            | 'G'
            | 'x'
            | 'I'
            | '0'..='9'
            | '$'
            | ','
            | '+'
            | '~'
            | '!'
            | ';'
            | '{'
            | '}' => {}
            ch if ch.is_whitespace() => {}
            _ => return false,
        }
    }
    true
}

/// True unless an awk program could write a file or run a command.
pub(super) fn awk_only_prints(args: &[String]) -> bool {
    !args.iter().any(|arg| {
        arg.starts_with("-f")
            || arg.starts_with("-i")
            || arg.contains("system(")
            || arg.contains("getline")
            || arg.contains("print >")
            || arg.contains('|') && !arg.contains("||")
            || arg.contains(">\"")
            || arg.contains("> \"")
            || arg.contains(">>")
    })
}

pub(super) struct Search<'a> {
    /// `None` lists files instead of searching them.
    pub(super) pattern: Option<&'a str>,
    pub(super) paths: Vec<&'a str>,
}

pub(super) fn search<'a>(program: &str, args: &'a [String]) -> Option<Search<'a>> {
    // The same letter can take a value in one tool and not in the other.
    let valued = if program == "rg" {
        "ABCmegtTfEMjrd"
    } else {
        "ABCmefdD"
    };
    let mut words = args.iter().map(String::as_str);
    let mut patterns = Vec::new();
    let mut positional = Vec::new();
    let mut list = false;
    while let Some(arg) = words.next() {
        if arg == "--" {
            positional.extend(words);
            break;
        }
        if let Some(long) = arg.strip_prefix("--") {
            let (name, value) = long
                .split_once('=')
                .map_or((long, None), |(name, value)| (name, Some(value)));
            match name {
                // These run another program.
                "pre" | "hostname-bin" => return None,
                "files" => list = true,
                "regexp" => patterns.push(value.or_else(|| words.next())?),
                "glob" | "iglob" | "type" | "type-not" | "max-count" | "after-context"
                | "before-context" | "context" | "file" | "sort" | "sortr" | "replace"
                | "encoding" | "max-columns" | "max-depth" | "threads" | "include" | "exclude"
                | "exclude-dir" | "colors"
                    if value.is_none() =>
                {
                    words.next()?;
                }
                "color" if value.is_none() && program == "rg" => {
                    words.next()?;
                }
                _ => {}
            }
        } else if let Some(flags) = arg.strip_prefix('-').filter(|flags| !flags.is_empty()) {
            let taking = flags
                .char_indices()
                .find(|(_, flag)| valued.contains(*flag));
            if let Some((index, flag)) = taking {
                let inline = &flags[index + 1..];
                let value = if inline.is_empty() {
                    words.next()?
                } else {
                    inline
                };
                if flag == 'e' {
                    patterns.push(value);
                } else if flag == 'f' {
                    return None;
                }
            }
        } else {
            positional.push(arg);
        }
    }
    if !list && patterns.is_empty() {
        if positional.is_empty() {
            return None;
        }
        patterns.push(positional.remove(0));
    }
    Some(Search {
        pattern: if list {
            None
        } else {
            patterns.first().copied()
        },
        paths: positional,
    })
}
