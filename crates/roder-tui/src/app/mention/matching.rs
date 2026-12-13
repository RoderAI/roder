use super::*;

pub(in crate::app) fn skill_candidates(skills: &[SkillDescriptor]) -> Vec<MentionCandidate> {
    let mut candidates: Vec<MentionCandidate> = skills
        .iter()
        .map(|skill| {
            let subtitle = skill
                .short_description
                .clone()
                .filter(|text| !text.trim().is_empty())
                .or_else(|| {
                    let trimmed = skill.description.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_string())
                });
            let mut haystacks = vec![skill.name.to_ascii_lowercase()];
            if let Some(subtitle) = &subtitle {
                haystacks.push(subtitle.to_ascii_lowercase());
            }
            MentionCandidate {
                insert: skill_insert_text(&skill.name),
                title: skill.name.clone(),
                subtitle,
                haystacks,
            }
        })
        .collect();
    candidates.sort_by(|a, b| a.title.cmp(&b.title));
    candidates.dedup_by(|a, b| a.title == b.title);
    candidates
}

/// Insert text for a skill mention. Simple names use the bare `$name` form the
/// invocation parser prefers; names with other characters fall back to the
/// braced `${name}` form.
fn skill_insert_text(name: &str) -> String {
    let simple = !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    if simple {
        format!("${name}")
    } else {
        format!("${{{name}}}")
    }
}

/// Walk the workspace rooted at `root`, returning workspace-relative file paths.
/// Honors `.gitignore` and skips hidden files and `.git` via [`WalkBuilder`].
pub(in crate::app) fn walk_workspace_files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let walker = WalkBuilder::new(root)
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .parents(true)
        .build();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(root) else {
            continue;
        };
        let display = relative.to_string_lossy();
        if display.is_empty() {
            continue;
        }
        files.push(display.replace('\\', "/"));
        if files.len() >= MAX_WORKSPACE_FILES {
            break;
        }
    }
    files.sort();
    files
}

/// Filtered, ranked file matches for `query`. Scores the full path and the
/// basename (with a bonus) so `cargo` ranks `Cargo.toml` above a deep path that
/// merely contains the substring.
pub(in crate::app) fn file_matches(
    files: &[String],
    query: &str,
    limit: usize,
) -> Vec<MentionMatch> {
    let query = query.trim();
    let mut scored: Vec<(i32, &String)> = files
        .iter()
        .filter_map(|path| file_score(path, query).map(|score| (score, path)))
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.len().cmp(&b.1.len()))
            .then_with(|| a.1.cmp(b.1))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|(_, path)| MentionMatch {
            insert: format!("@{path}"),
            title: path.clone(),
            subtitle: None,
        })
        .collect()
}

pub(super) fn file_score(path: &str, query: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let basename = path.rsplit('/').next().unwrap_or(path);
    let mut best = score_text(path, query);
    if let Some(name_score) = score_text(basename, query) {
        best = Some(best.map_or(name_score + 40, |current| current.max(name_score + 40)));
    }
    best
}

/// Filtered, ranked skill or plugin matches for `query`.
pub(in crate::app) fn candidate_matches(
    candidates: &[MentionCandidate],
    query: &str,
    limit: usize,
) -> Vec<MentionMatch> {
    let query = query.trim();
    let mut scored: Vec<(i32, &MentionCandidate)> = candidates
        .iter()
        .filter_map(|candidate| candidate_score(candidate, query).map(|score| (score, candidate)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, candidate)| MentionMatch {
            insert: candidate.insert.clone(),
            title: candidate.title.clone(),
            subtitle: candidate.subtitle.clone(),
        })
        .collect()
}

fn candidate_score(candidate: &MentionCandidate, query: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    // Name match (first haystack) outranks description matches.
    let mut best = candidate
        .haystacks
        .first()
        .and_then(|name| score_text(name, query).map(|score| score + 40));
    for haystack in candidate.haystacks.iter().skip(1) {
        if let Some(score) = score_text(haystack, query) {
            best = Some(best.map_or(score, |current| current.max(score)));
        }
    }
    best
}

/// Subsequence-aware fuzzy score shared by both pickers. Mirrors the palette
/// scorer: exact > prefix > substring > scattered subsequence.
fn score_text(text: &str, query: &str) -> Option<i32> {
    let text = text.to_ascii_lowercase();
    let query = query.to_ascii_lowercase();
    if text == query {
        return Some(300);
    }
    if text.starts_with(&query) {
        return Some(240 - text.len() as i32);
    }
    if let Some(index) = text.find(&query) {
        return Some(180 - index as i32);
    }
    fuzzy_subsequence_score(&text, &query)
}

fn fuzzy_subsequence_score(text: &str, query: &str) -> Option<i32> {
    let mut score = 90;
    let mut last_match: Option<usize> = None;
    let mut chars = text.char_indices();
    for query_char in query.chars() {
        let (index, _) = chars.find(|(_, text_char)| *text_char == query_char)?;
        if let Some(last) = last_match {
            score -= (index - last - 1).min(12) as i32;
        } else {
            score -= index.min(12) as i32;
        }
        last_match = Some(index);
    }
    Some(score)
}

/// Height of the mention menu, including its header row.
pub(in crate::app) fn mention_menu_height(matches: Option<&[MentionMatch]>) -> u16 {
    match matches {
        Some(matches) if !matches.is_empty() => 1 + matches.len().min(MAX_VISIBLE_MENTIONS) as u16,
        _ => 0,
    }
}

/// Render the mention menu widget. `selection` is clamped by the caller.
pub(in crate::app) fn mention_menu(
    kind: MentionKind,
    matches: &[MentionMatch],
    selection: usize,
    theme: Theme,
) -> Paragraph<'static> {
    if matches.is_empty() {
        return Paragraph::new(Text::default());
    }
    let selected_index = selection.min(matches.len().saturating_sub(1));
    let mut lines = Vec::with_capacity(matches.len() + 1);
    lines.push(Line::from(vec![
        Span::styled(format!(" {} ", kind.title()), theme.strong()),
        Span::styled(
            format!("{} mention  tab/enter insert  up/down select", kind.sigil()),
            theme.subtle(),
        ),
    ]));
    for (index, matched) in matches.iter().take(MAX_VISIBLE_MENTIONS).enumerate() {
        let selected = index == selected_index;
        let marker = if selected { ">" } else { " " };
        let style = if selected {
            theme.selected()
        } else {
            theme.text()
        };
        let mut spans = vec![
            Span::styled(format!(" {marker} "), theme.subtle()),
            Span::styled(matched.title.clone(), style),
        ];
        if let Some(subtitle) = &matched.subtitle {
            spans.push(Span::styled(
                format!("  {}", truncate(subtitle, 64)),
                theme.muted(),
            ));
        }
        lines.push(Line::from(spans));
    }
    Paragraph::new(Text::from(lines)).style(theme.text())
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}
