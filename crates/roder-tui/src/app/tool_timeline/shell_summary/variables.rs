//! Replacing shell variables whose values are known.

pub(super) fn mentions(word: &str, name: &str) -> bool {
    substitute(word, name, "") != word
}

/// Replaces `$name` and `${name}`.
pub(super) fn substitute(word: &str, name: &str, value: &str) -> String {
    let mut out = String::new();
    let mut rest = word;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let braced = rest
            .strip_prefix('{')
            .and_then(|rest| rest.strip_prefix(name))
            .and_then(|rest| rest.strip_prefix('}'));
        let bare = rest
            .strip_prefix(name)
            .filter(|rest| !rest.starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_'));
        if let Some(after) = braced.or(bare) {
            out.push_str(value);
            rest = after;
        } else {
            out.push('$');
        }
    }
    out.push_str(rest);
    out
}
