use roder_api::knowledge::KnowledgeDocument;
use roder_api::memory::MemoryScope;

/// Cap on document bodies. Knowledge documents are larger than memories but
/// must stay readable through paginated tools.
pub const MAX_BODY_BYTES: usize = 256 * 1024;
const MAX_TITLE_BYTES: usize = 512;
const SNIPPET_CONTEXT_BYTES: usize = 120;

pub(super) fn validate_title(title: &str) -> anyhow::Result<()> {
    if title.trim().is_empty() {
        anyhow::bail!("knowledge title must not be empty");
    }
    if title.len() > MAX_TITLE_BYTES {
        anyhow::bail!(
            "knowledge title is {} bytes; the limit is {MAX_TITLE_BYTES}",
            title.len()
        );
    }
    if title.contains('\n') {
        anyhow::bail!("knowledge title must be a single line");
    }
    Ok(())
}

pub(super) fn validate_body(body: &str) -> anyhow::Result<()> {
    if body.len() > MAX_BODY_BYTES {
        anyhow::bail!(
            "knowledge body is {} bytes; the limit is {MAX_BODY_BYTES} bytes — split the document",
            body.len()
        );
    }
    Ok(())
}

pub(super) fn matches_scope(
    doc: &KnowledgeDocument,
    scope: Option<&MemoryScope>,
    include_global: bool,
) -> bool {
    match scope {
        None => true,
        Some(scope) => doc.scope == *scope || (include_global && doc.scope == MemoryScope::Global),
    }
}

pub(super) fn lexical_score(query: &str, text: &str) -> f32 {
    let query = query.to_lowercase();
    let text = text.to_lowercase();
    let terms = query.split_whitespace().collect::<Vec<_>>();
    if terms.is_empty() {
        return 1.0;
    }
    terms.iter().filter(|term| text.contains(**term)).count() as f32 / terms.len() as f32
}

pub(super) fn snippet_around_match(body: &str, query: &str) -> Option<String> {
    let lower_body = body.to_lowercase();
    let position = query
        .to_lowercase()
        .split_whitespace()
        .find_map(|term| lower_body.find(term))?;
    let mut start = position.saturating_sub(SNIPPET_CONTEXT_BYTES);
    while start > 0 && !body.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (position + SNIPPET_CONTEXT_BYTES).min(body.len());
    while end < body.len() && !body.is_char_boundary(end) {
        end += 1;
    }
    let mut snippet = body[start..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if start > 0 {
        snippet = format!("...{snippet}");
    }
    if end < body.len() {
        snippet.push_str("...");
    }
    Some(snippet)
}

pub(super) fn bounded_snippet(body: &str) -> String {
    const MAX: usize = 180;
    if body.chars().count() <= MAX {
        body.to_string()
    } else {
        let mut out = body.chars().take(MAX).collect::<String>();
        out.push_str("...");
        out
    }
}

pub(super) fn sanitize_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    if out.is_empty() {
        "default".to_string()
    } else {
        out
    }
}

pub(super) fn parse_scope_dir(dir: &str) -> MemoryScope {
    match dir {
        "global" => MemoryScope::Global,
        value if value.starts_with("project-") => {
            MemoryScope::Project(value.trim_start_matches("project-").to_string())
        }
        value if value.starts_with("workspace-") => {
            MemoryScope::Workspace(value.trim_start_matches("workspace-").to_string())
        }
        value if value.starts_with("user-") => {
            MemoryScope::User(value.trim_start_matches("user-").to_string())
        }
        value if value.starts_with("thread-") => {
            MemoryScope::Thread(value.trim_start_matches("thread-").to_string())
        }
        value => MemoryScope::Project(value.to_string()),
    }
}
