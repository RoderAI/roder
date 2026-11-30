use super::*;
use roder_api::skills::{SkillActivationState, SkillExposure, SkillSource};

fn skill(name: &str, description: &str) -> SkillDescriptor {
    SkillDescriptor {
        id: name.to_string(),
        name: name.to_string(),
        canonical_path: format!("test://{name}/SKILL.md"),
        source: SkillSource::Workspace,
        exposure: SkillExposure::Global,
        activation: SkillActivationState::Enabled,
        description: description.to_string(),
        short_description: None,
        experimental: false,
        diagnostics: Vec::new(),
        agent_metadata: None,
    }
}

#[test]
fn detects_file_token_at_cursor_end() {
    let token = active_mention_token("review @src/ma", 14).unwrap();
    assert_eq!(token.kind, MentionKind::File);
    assert_eq!(token.query, "src/ma");
}

#[test]
fn detects_skill_token_at_start_of_line() {
    let token = active_mention_token("$rev", 4).unwrap();
    assert_eq!(token.kind, MentionKind::Skill);
    assert_eq!(token.query, "rev");
}

#[test]
fn empty_token_opens_picker_immediately() {
    let token = active_mention_token("look at @", 9).unwrap();
    assert_eq!(token.kind, MentionKind::File);
    assert_eq!(token.query, "");
}

#[test]
fn ignores_email_like_at_signs() {
    assert_eq!(active_mention_token("mail me at foo@bar", 18), None);
}

#[test]
fn ignores_cursor_inside_token() {
    // Cursor before the trailing token chars -> not at the token end.
    assert_eq!(active_mention_token("@src/main", 4), None);
}

#[test]
fn skill_token_rejects_path_separators() {
    assert_eq!(active_mention_token("$a/b", 4), None);
}

#[test]
fn file_matches_rank_basename_hits_first() {
    let files = vec![
        "deep/nested/cargo_helpers.rs".to_string(),
        "Cargo.toml".to_string(),
    ];
    let matches = file_matches(&files, "cargo");
    assert_eq!(matches[0].insert, "@Cargo.toml");
    assert_eq!(matches[0].title, "Cargo.toml");
}

#[test]
fn skill_matches_filter_and_insert_dollar_token() {
    let candidates = skill_candidates(&[
        skill("review-environments", "Review verifiers environments"),
        skill("deep-research", "Research harness"),
    ]);
    let matches = skill_matches(&candidates, "review");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].insert, "$review-environments");
    assert_eq!(
        matches[0].subtitle.as_deref(),
        Some("Review verifiers environments")
    );
}

#[test]
fn namespaced_skill_uses_braced_insert() {
    let candidates = skill_candidates(&[skill("anthropic-skills:docx", "Word docs")]);
    assert_eq!(candidates[0].insert, "${anthropic-skills:docx}");
}

#[test]
fn empty_query_lists_all_candidates() {
    let candidates = skill_candidates(&[skill("a", ""), skill("b", "")]);
    assert_eq!(skill_matches(&candidates, "").len(), 2);
}

#[test]
fn menu_height_includes_header_row() {
    let matches = vec![MentionMatch {
        insert: "@a".to_string(),
        title: "a".to_string(),
        subtitle: None,
    }];
    assert_eq!(mention_menu_height(Some(&matches)), 2);
    assert_eq!(mention_menu_height(Some(&[])), 0);
    assert_eq!(mention_menu_height(None), 0);
}
