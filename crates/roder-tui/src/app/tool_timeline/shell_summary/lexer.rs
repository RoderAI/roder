//! Splits a shell script into its commands, for display only. Anything it does
//! not understand makes the whole script opaque rather than half described.

const MAX_LEN: usize = 32 * 1024;
const MAX_DEPTH: usize = 6;

/// Stands in for a command substitution. Its commands are listed separately.
pub(super) const SUBSTITUTED: &str = "$(…)";

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Command {
    pub(super) words: Vec<String>,
    /// Reads the output of the command before it.
    pub(super) piped: bool,
    /// Files redirected into and out of the command.
    pub(super) inputs: Vec<String>,
    pub(super) outputs: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct Script {
    pub(super) commands: Vec<Command>,
    /// Names the script defines. Their bodies are part of `commands`.
    pub(super) functions: Vec<String>,
}

/// Words that can come before a command's name.
pub(super) fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "if" | "then" | "elif" | "else" | "while" | "until" | "do" | "!" | "{" | "time"
    )
}

/// `command_end` receives the end of each command, including its separator.
pub(super) fn lex(source: &str, command_end: impl FnMut(usize)) -> Option<Script> {
    if source.len() > MAX_LEN {
        return None;
    }
    lex_nested(source, command_end, 0)
}

fn lex_nested(source: &str, mut command_end: impl FnMut(usize), depth: usize) -> Option<Script> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut lexer = Lexer {
        source,
        at: 0,
        depth,
        script: Script::default(),
        command: Command::default(),
    };
    let mut groups = 0usize;
    // After `)` or a function's `()`, a separator needs no command before it.
    let mut closed = false;
    // `|`, `&&` and `||` need a command after them.
    let mut dangling = false;
    let mut heredocs = Vec::new();
    while let Some(ch) = lexer.peek() {
        match ch {
            '\n' | ';' | '|' | '&' if lexer.rest().starts_with("&>") => {
                lexer.redirect(&mut heredocs)?;
            }
            '\n' | ';' | '|' | '&' => {
                lexer.at += 1;
                let doubled = matches!(ch, '|' | '&') && lexer.eat(ch);
                // `|&` pipes stderr as well.
                if ch == '|' && !doubled {
                    lexer.eat('&');
                }
                if lexer.command_is_empty() {
                    if !closed && ch != '\n' {
                        return None;
                    }
                } else {
                    lexer.finish_command();
                    command_end(lexer.at);
                    dangling = false;
                }
                closed = false;
                if ch == '|' || doubled {
                    lexer.command.piped = !doubled;
                    dangling = true;
                }
                if ch == '\n' {
                    for (delimiter, literal) in heredocs.drain(..) {
                        lexer.skip_heredoc(&delimiter, literal)?;
                    }
                }
            }
            '#' => lexer.at += lexer.rest().find('\n').unwrap_or(lexer.rest().len()),
            '(' if lexer.awaits_program() => {
                lexer.at += 1;
                groups += 1;
            }
            ')' => {
                groups = groups.checked_sub(1)?;
                lexer.at += 1;
                if !lexer.command_is_empty() {
                    lexer.finish_command();
                }
                closed = true;
                dangling = false;
            }
            '<' | '>' => lexer.redirect(&mut heredocs)?,
            ch if ch.is_whitespace() => lexer.at += ch.len_utf8(),
            _ => {
                let start = lexer.at;
                let word = lexer.word()?;
                let descriptor = matches!(lexer.peek(), Some('<' | '>'))
                    && lexer.source[start..lexer.at]
                        .bytes()
                        .all(|b| b.is_ascii_digit());
                if descriptor {
                    lexer.redirect(&mut heredocs)?;
                } else if lexer.command.words.is_empty() && lexer.rest().starts_with("()") {
                    lexer.at += 2;
                    lexer.script.functions.push(word);
                    closed = true;
                } else if lexer.awaits_program() && word == "[[" {
                    let end = lexer.rest().find("]]")?;
                    if lexer.rest()[..end].contains(['`', '(']) {
                        return None;
                    }
                    lexer.at += end + 2;
                    lexer.command.words.push(word);
                } else if lexer.awaits_program() && word == "case" {
                    return None;
                } else {
                    lexer.command.words.push(word);
                }
            }
        }
    }
    if groups > 0 || !heredocs.is_empty() || (dangling && lexer.command_is_empty()) {
        return None;
    }
    if !lexer.command_is_empty() {
        lexer.finish_command();
    }
    (!lexer.script.commands.is_empty()).then_some(lexer.script)
}

struct Lexer<'a> {
    source: &'a str,
    at: usize,
    depth: usize,
    script: Script,
    command: Command,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.at += ch.len_utf8();
        Some(ch)
    }

    fn eat(&mut self, expected: char) -> bool {
        let found = self.peek() == Some(expected);
        if found {
            self.at += expected.len_utf8();
        }
        found
    }

    fn command_is_empty(&self) -> bool {
        self.command.words.is_empty()
            && self.command.inputs.is_empty()
            && self.command.outputs.is_empty()
    }

    fn awaits_program(&self) -> bool {
        self.command.words.iter().all(|word| is_keyword(word))
    }

    fn finish_command(&mut self) {
        let command = std::mem::take(&mut self.command);
        self.script.commands.push(command);
    }

    fn word(&mut self) -> Option<String> {
        let mut word = String::new();
        while let Some(ch) = self.peek() {
            match ch {
                '|' | '&' | ';' | '<' | '>' | ')' => break,
                ch if ch.is_whitespace() => break,
                '(' if word.ends_with('=') => {
                    // An array. Its values are data, unless they run something.
                    self.at += 1;
                    let values = self.balanced()?;
                    if values.contains(['`', '(']) {
                        return None;
                    }
                    word.push_str("(…)");
                }
                '(' if !word.is_empty() && self.rest().starts_with("()") => break,
                '(' => return None,
                '\'' => {
                    self.at += 1;
                    let end = self.rest().find('\'')?;
                    word.push_str(&self.rest()[..end]);
                    self.at += end + 1;
                }
                '"' => {
                    self.at += 1;
                    self.double_quoted(&mut word)?;
                }
                '\\' => {
                    self.at += 1;
                    let next = self.next()?;
                    if next != '\n' {
                        word.push(next);
                    }
                }
                '$' | '`' => self.expansion(&mut word)?,
                _ => {
                    self.at += ch.len_utf8();
                    word.push(ch);
                }
            }
        }
        Some(word)
    }

    fn double_quoted(&mut self, word: &mut String) -> Option<()> {
        loop {
            match self.peek()? {
                '"' => {
                    self.at += 1;
                    return Some(());
                }
                '\\' => {
                    self.at += 1;
                    match self.next()? {
                        '\n' => {}
                        next @ ('"' | '\\' | '$' | '`') => word.push(next),
                        next => {
                            word.push('\\');
                            word.push(next);
                        }
                    }
                }
                '$' if self.rest().starts_with("$'") => {
                    self.at += 1;
                    word.push('$');
                }
                '$' | '`' => self.expansion(word)?,
                ch => {
                    self.at += ch.len_utf8();
                    word.push(ch);
                }
            }
        }
    }

    /// Variables stay as written. Substitutions add the commands they run.
    fn expansion(&mut self, word: &mut String) -> Option<()> {
        if self.eat('`') {
            let start = self.at;
            while self.next()? != '`' {
                if self.source[..self.at].ends_with('\\') {
                    self.next()?;
                }
            }
            word.push_str(SUBSTITUTED);
            return self.nested(&self.source[start..self.at - 1]);
        }
        self.at += 1;
        match self.peek() {
            Some('(') => {
                self.at += 1;
                let body = self.balanced()?;
                word.push_str(SUBSTITUTED);
                if body.starts_with('(') {
                    // Arithmetic.
                    (!body.contains('`') && !body.contains("$(")).then_some(())
                } else {
                    self.nested(body)
                }
            }
            Some('{') => {
                let end = self.rest().find('}')?;
                let name = &self.rest()[..=end];
                if name.contains(['`', '(']) {
                    return None;
                }
                word.push('$');
                word.push_str(name);
                self.at += end + 1;
                Some(())
            }
            Some('\'') => {
                self.at += 1;
                loop {
                    match self.next()? {
                        '\'' => return Some(()),
                        '\\' => word.push(self.next()?),
                        ch => word.push(ch),
                    }
                }
            }
            _ => {
                word.push('$');
                Some(())
            }
        }
    }

    fn nested(&mut self, source: &str) -> Option<()> {
        if source.trim().is_empty() {
            return Some(());
        }
        let script = lex_nested(source, |_| {}, self.depth + 1)?;
        self.script.commands.extend(script.commands);
        self.script.functions.extend(script.functions);
        Some(())
    }

    /// The text up to the `)` matching an already consumed `(`.
    fn balanced(&mut self) -> Option<&'a str> {
        let start = self.at;
        let mut open = 1;
        let mut quoted = false;
        loop {
            match self.next()? {
                '\\' => {
                    self.next()?;
                }
                '"' => quoted = !quoted,
                '\'' if !quoted => self.at += self.rest().find('\'')? + 1,
                // A substitution inside quotes has quotes of its own.
                '$' if quoted && self.eat('(') => {
                    self.balanced()?;
                }
                '(' if !quoted => open += 1,
                ')' if !quoted => {
                    open -= 1;
                    if open == 0 {
                        return Some(&self.source[start..self.at - 1]);
                    }
                }
                _ => {}
            }
        }
    }

    fn redirect(&mut self, heredocs: &mut Vec<(String, bool)>) -> Option<()> {
        self.eat('&');
        let input = self.next()? == '<';
        if self.peek() == Some('(') {
            // Process substitution: the command's own words follow.
            self.at += 1;
            let body = self.balanced()?;
            self.command.words.push(SUBSTITUTED.into());
            return self.nested(body);
        }
        let here_string = self.rest().starts_with("<<");
        let heredoc = input && !here_string && self.eat('<');
        if here_string {
            self.at += 2;
        } else if heredoc {
            self.eat('-');
        } else if !input {
            // `>>` and `>|`.
            let _ = self.eat('>') || self.eat('|');
        }
        let descriptor = self.eat('&');
        while self.peek().is_some_and(|ch| ch == ' ' || ch == '\t') {
            self.at += 1;
        }
        if self.rest().starts_with("<(") {
            return self.redirect(heredocs);
        }
        let start = self.at;
        let target = self.word()?;
        if start == self.at {
            return None;
        }
        if heredoc {
            let literal = self.source[start..self.at].contains(['\'', '"', '\\']);
            heredocs.push((target, literal));
        } else if !here_string
            && !descriptor
            && !matches!(
                target.as_str(),
                "/dev/null" | "/dev/stdout" | "/dev/stderr" | "/dev/stdin" | "/dev/tty"
            )
        {
            if input {
                self.command.inputs.push(target);
            } else {
                self.command.outputs.push(target);
            }
        }
        Some(())
    }

    fn skip_heredoc(&mut self, delimiter: &str, literal: bool) -> Option<()> {
        loop {
            if self.rest().is_empty() {
                return None;
            }
            let line = self.rest().split('\n').next().unwrap_or_default();
            self.at = (self.at + line.len() + 1).min(self.source.len());
            if line.trim_start_matches('\t') == delimiter {
                return Some(());
            }
            // An unquoted heredoc runs the substitutions in its text.
            if !literal && (line.contains("$(") || line.contains('`')) {
                return None;
            }
        }
    }
}
