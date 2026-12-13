use super::*;

pub(in crate::app) fn image_attachments_from_paste(
    text: &str,
    root: Option<&Path>,
) -> Option<Vec<PromptAttachment>> {
    let tokens = shell_like_tokens(text);
    if tokens.is_empty() {
        return None;
    }
    let mut attachments = Vec::new();
    for token in tokens {
        let path = image_path_from_token(&token, root)?;
        if !attachments
            .iter()
            .any(|existing: &PromptAttachment| existing.path() == Some(path.as_path()))
        {
            attachments.push(PromptAttachment::new(path));
        }
    }
    (!attachments.is_empty()).then_some(attachments)
}

fn image_path_from_token(token: &str, root: Option<&Path>) -> Option<PathBuf> {
    let path = if let Some(uri) = token.strip_prefix("file://") {
        path_from_file_uri(uri)?
    } else {
        expand_home_path(token)
    };
    if !is_image_path(&path) {
        return None;
    }
    if path.is_absolute() {
        return Some(path);
    }
    let resolved = root?.join(&path);
    (resolved.exists() || path.starts_with(".") || path.starts_with("..")).then_some(resolved)
}

fn path_from_file_uri(uri: &str) -> Option<PathBuf> {
    let decoded = percent_decode(uri)?;
    #[cfg(windows)]
    {
        let path = decoded.strip_prefix('/').filter(|path| {
            let bytes = path.as_bytes();
            bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
        });
        Some(PathBuf::from(path.unwrap_or(&decoded)))
    }
    #[cfg(not(windows))]
    {
        Some(PathBuf::from(decoded))
    }
}

pub(in crate::app) fn is_image_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "tif"
            | "tiff"
            | "heic"
            | "heif"
            | "avif"
            | "svg"
    )
}

fn shell_like_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut chars = text.trim().chars().peekable();
    while let Some(ch) = chars.next() {
        match (ch, quote) {
            ('\\', _) => {
                if chars.peek().is_some_and(|next| shell_escape_char(*next)) {
                    let next = chars.next().expect("peeked next shell escape");
                    current.push(next);
                } else {
                    current.push(ch);
                }
            }
            ('\'' | '"', None) => quote = Some(ch),
            ('\'' | '"', Some(active)) if active == ch => quote = None,
            (ch, None) if ch.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn shell_escape_char(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '\\' | '\'' | '"')
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes.get(i + 1).copied()?;
            let lo = bytes.get(i + 2).copied()?;
            decoded.push(hex_value(hi)? * 16 + hex_value(lo)?);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn expand_home_path(value: &str) -> PathBuf {
    if let Some(stripped) = value.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(stripped);
    }
    PathBuf::from(value)
}
