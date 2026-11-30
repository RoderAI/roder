use super::*;

pub(in crate::app) fn slash_command_menu_height<T>(matches: Option<&[T]>) -> u16 {
    let Some(matches) = matches else {
        return 0;
    };
    if matches.is_empty() {
        0
    } else {
        1 + matches.len().min(MAX_VISIBLE_SLASH_COMMANDS) as u16
    }
}

pub(in crate::app) fn inline_completion_menu_height<T>(matches: Option<&[T]>) -> u16 {
    let Some(matches) = matches else {
        return 0;
    };
    if matches.is_empty() {
        0
    } else {
        1 + matches.len().min(MAX_VISIBLE_INLINE_COMPLETIONS) as u16
    }
}

pub(in crate::app) fn inline_completion_height_when_mentions_hidden<T>(
    matches: Option<&[T]>,
    mention_open: bool,
) -> u16 {
    if mention_open {
        0
    } else {
        inline_completion_menu_height(matches)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) struct InlineCompletionQuery<'a> {
    pub(in crate::app) kind: InlineCompletionKind,
    pub(in crate::app) term: &'a str,
}

pub(in crate::app) fn inline_completion_query(input: &str) -> Option<InlineCompletionQuery<'_>> {
    let trimmed = input.trim_start();
    if let Some(rest) = trimmed.strip_prefix('@') {
        if rest.contains(char::is_whitespace) {
            return None;
        }
        return Some(InlineCompletionQuery {
            kind: InlineCompletionKind::File,
            term: rest,
        });
    }
    if let Some(rest) = trimmed.strip_prefix('$') {
        if rest.contains(char::is_whitespace) {
            return None;
        }
        return Some(InlineCompletionQuery {
            kind: InlineCompletionKind::Skill,
            term: rest,
        });
    }
    None
}

pub(in crate::app) fn matching_file_completions(
    files: &[FileCompletionItem],
    term: &str,
) -> Vec<InlineCompletionItem> {
    let term = term.to_ascii_lowercase();
    files
        .iter()
        .filter(|file| term.is_empty() || file.path.to_ascii_lowercase().contains(&term))
        .take(MAX_VISIBLE_INLINE_COMPLETIONS)
        .cloned()
        .map(InlineCompletionItem::File)
        .collect()
}

pub(in crate::app) fn matching_skill_completions(
    skills: &[SkillDescriptor],
    term: &str,
) -> Vec<InlineCompletionItem> {
    let term = term.to_ascii_lowercase();
    skills
        .iter()
        .filter(|skill| skill.activation != SkillActivationState::Disabled)
        .filter(|skill| {
            term.is_empty()
                || skill.name.to_ascii_lowercase().contains(&term)
                || skill.description.to_ascii_lowercase().contains(&term)
        })
        .take(MAX_VISIBLE_INLINE_COMPLETIONS)
        .cloned()
        .map(|skill| InlineCompletionItem::Skill(Box::new(skill)))
        .collect()
}

pub(in crate::app) async fn skills_list_for_composer<C>(
    client: &C,
) -> anyhow::Result<Vec<SkillDescriptor>>
where
    C: AppClient,
{
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("skills/list")),
            method: "skills/list".to_string(),
            params: None,
        })
        .await;
    let mut skills = decode_response::<roder_protocol::SkillsListResult>(res)?.skills;
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(skills)
}

pub(in crate::app) fn local_skill_completion_items(
    workspace: Option<&Path>,
) -> Vec<SkillDescriptor> {
    let workspace = workspace.unwrap_or_else(|| Path::new("."));
    let mut options = roder_skills::SkillRegistryOptions::new(workspace);
    let agents = workspace.join(".agents/skills");
    if agents.is_dir() {
        options.roots.push(roder_skills::SkillRoot::workspace(
            agents,
            "workspace://.agents/skills",
        ));
    }
    let claude = workspace.join(".claude/skills");
    if claude.is_dir() {
        options.roots.push(roder_skills::SkillRoot::workspace(
            claude,
            "workspace://.claude/skills",
        ));
    }
    let registry = roder_skills::SkillRegistry::load(options);
    registry
        .skills()
        .iter()
        .map(|skill| skill.descriptor.clone())
        .chain(direct_workspace_skill_descriptors(workspace))
        .fold(Vec::new(), |mut skills, skill| {
            if !skills
                .iter()
                .any(|existing: &SkillDescriptor| existing.name == skill.name)
            {
                skills.push(skill);
            }
            skills
        })
}

pub(in crate::app) fn direct_workspace_skill_descriptors(workspace: &Path) -> Vec<SkillDescriptor> {
    let workspace = workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf());
    workspace
        .ancestors()
        .flat_map(|root| {
            [
                (root.join(".agents/skills"), "workspace://.agents/skills"),
                (root.join(".claude/skills"), "workspace://.claude/skills"),
            ]
        })
        .flat_map(|(root, canonical_prefix)| direct_skill_descriptors(&root, canonical_prefix))
        .collect()
}

pub(in crate::app) fn direct_skill_descriptors(
    root: &Path,
    canonical_prefix: &str,
) -> Vec<SkillDescriptor> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path().join("SKILL.md");
            if !path.is_file() {
                return None;
            }
            direct_skill_descriptor_from_path(&path, canonical_prefix)
        })
        .collect()
}

pub(in crate::app) fn direct_skill_descriptor_from_path(
    path: &Path,
    canonical_prefix: &str,
) -> Option<SkillDescriptor> {
    let text = std::fs::read_to_string(path).ok()?;
    let frontmatter = text.strip_prefix("---\n")?.split_once("\n---")?.0;
    let name = yaml_scalar(frontmatter, "name").or_else(|| {
        path.parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_string)
    })?;
    let description = yaml_scalar(frontmatter, "description").unwrap_or_else(|| name.clone());
    Some(SkillDescriptor {
        id: format!("workspace:{name}"),
        name: name.clone(),
        canonical_path: format!("{canonical_prefix}/{name}/SKILL.md"),
        source: roder_api::skills::SkillSource::Workspace,
        exposure: roder_api::skills::SkillExposure::DirectOnly,
        activation: SkillActivationState::Enabled,
        description,
        short_description: None,
        experimental: false,
        diagnostics: Vec::new(),
        agent_metadata: None,
    })
}

pub(in crate::app) fn yaml_scalar(frontmatter: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    frontmatter.lines().find_map(|line| {
        let value = line.trim().strip_prefix(&prefix)?.trim();
        (!value.is_empty()).then(|| value.trim_matches('"').trim_matches('\'').to_string())
    })
}

pub(in crate::app) fn workspace_file_completion_items(root: &Path) -> Vec<FileCompletionItem> {
    let mut paths =
        git_file_completion_paths(root).unwrap_or_else(|| walked_file_completion_paths(root));
    paths.sort();
    paths.dedup();
    paths.truncate(MAX_FILE_COMPLETION_CACHE);
    paths
        .into_iter()
        .map(|path| FileCompletionItem { path })
        .collect()
}

pub(in crate::app) fn git_file_completion_paths(root: &Path) -> Option<Vec<String>> {
    let output = std::process::Command::new("git")
        .args(["ls-files", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let files = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(MAX_FILE_COMPLETION_CACHE)
        .map(str::to_string)
        .collect::<Vec<_>>();
    (!files.is_empty()).then_some(files)
}

pub(in crate::app) fn walked_file_completion_paths(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if files.len() >= MAX_FILE_COMPLETION_CACHE {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if should_skip_file_completion_path(&name) {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                files.push(relative_file_completion_path(root, &path));
                if files.len() >= MAX_FILE_COMPLETION_CACHE {
                    break;
                }
            }
        }
    }
    files
}

pub(in crate::app) fn should_skip_file_completion_path(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "node_modules" | ".DS_Store" | ".roder"
    )
}

pub(in crate::app) fn relative_file_completion_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

pub(in crate::app) fn slash_command_preview_height<T>(matches: Option<&[T]>) -> u16 {
    matches
        .filter(|matches| !matches.is_empty())
        .map(|_| 1)
        .unwrap_or_default()
}
