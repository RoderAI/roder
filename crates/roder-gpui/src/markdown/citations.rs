use std::borrow::Cow;

// These provider references have no destination in a native message.
// Strip only the control records, never the source text or Markdown links.
pub(super) fn clean(text: &str) -> Cow<'_, str> {
    const OPEN: char = '\u{e200}';
    const START: &str = "\u{e200}cite\u{e202}";
    const END: char = '\u{e201}';
    if !text.contains(OPEN) {
        return Cow::Borrowed(text);
    }
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(OPEN) {
        output.push_str(&rest[..i]);
        rest = &rest[i..];
        // The renderer can see a prefix at any streaming token boundary.
        if START.starts_with(rest) {
            rest = "";
            break;
        }
        let Some(body) = rest.strip_prefix(START) else {
            output.push(OPEN);
            rest = &rest[OPEN.len_utf8()..];
            continue;
        };
        let end = body
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '\u{e202}' && c != '_')
            .unwrap_or(body.len());
        rest = body[end..].strip_prefix(END).unwrap_or(&body[end..]);
        if output.ends_with(' ')
            && (rest.is_empty() || rest.starts_with([' ', '.', ',', ';', ':', '!', '?']))
        {
            output.pop();
        }
    }
    output.push_str(rest);
    Cow::Owned(output)
}
