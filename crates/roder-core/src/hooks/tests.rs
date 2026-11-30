use super::runner::parse_pre_tool_use_output;
use super::*;
#[test]
fn roder_path_has_precedence() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp.path().join(".roder")).unwrap();
    std::fs::create_dir_all(temp.path().join(".codex")).unwrap();
    std::fs::write(temp.path().join(".roder/hooks.json"), r#"{"hooks":{}}"#).unwrap();
    std::fs::write(temp.path().join(".codex/hooks.json"), r#"{"hooks":{}}"#).unwrap();
    assert_eq!(hooks_path(temp.path()).unwrap().1, "roder");
}

#[test]
fn matcher_uses_codex_regex_semantics() {
    assert_eq!(matcher_matches(Some("Read|Write"), Some("Write")), Ok(true));
    assert_eq!(matcher_matches(Some("Read"), Some("Write")), Ok(false));
    assert_eq!(matcher_matches(None, Some("anything")), Ok(true));

    // An unusable matcher reports itself instead of quietly not matching.
    let problem = matcher_matches(Some("Read("), Some("Read")).unwrap_err();
    assert!(problem.contains("invalid matcher"), "{problem}");
}

#[test]
fn prompt_and_agent_handlers_accept_unit_and_roder_prompt_forms() {
    let unit_prompt: HookHandler = serde_json::from_str(r#"{"type":"prompt"}"#).unwrap();
    let prompted_agent: HookHandler =
        serde_json::from_str(r#"{"type":"agent","prompt":"Review ${tool_name}"}"#).unwrap();
    assert!(matches!(unit_prompt, HookHandler::Prompt { prompt: None }));
    assert!(matches!(
        prompted_agent,
        HookHandler::Agent { prompt: Some(_) }
    ));
}

#[test]
fn hook_output_parses_deny_and_rewrite() {
    let deny: Value = serde_json::from_str(r#"{"decision":"deny","reason":"no"}"#).unwrap();
    assert_eq!(deny.get("decision").and_then(Value::as_str), Some("deny"));
    let rewrite: Value =
        serde_json::from_str(r#"{"hookSpecificOutput":{"updatedInput":{"path":"safe"}}}"#).unwrap();
    assert_eq!(
        rewrite
            .pointer("/hookSpecificOutput/updatedInput/path")
            .and_then(Value::as_str),
        Some("safe")
    );
}

#[test]
fn truncate_respects_a_byte_budget_and_char_boundaries() {
    // Multi-byte input used to slip through at up to 4x the cap because the
    // budget counted chars.
    let wide = "\u{4e2d}".repeat(MAX_OUTPUT_BYTES);
    let trimmed = truncate(&wide, None);
    assert!(trimmed.len() <= MAX_OUTPUT_BYTES, "{}", trimmed.len());
    assert!(
        trimmed.chars().all(|c| c == '\u{4e2d}'),
        "cut mid-character"
    );

    // additionalContextLimit narrows the budget but can never widen it.
    assert_eq!(truncate("abcdef", Some(3)), "abc");
    assert_eq!(truncate("abcdef", Some(usize::MAX)).len(), 6);
    assert_eq!(truncate("abc", None), "abc");
}

#[test]
fn copied_codex_configuration_accepts_all_event_and_command_fields() {
    let file: HooksFile = serde_json::from_str(
        r#"{
            "hooks": {
                "PermissionRequest": [{"matcher":"shell","hooks":[{
                    "type":"command","command":"echo hook",
                    "commandWindows":"echo hook","timeout":2,
                    "async":false,"statusMessage":"checking",
                    "additionalContextLimit":2500
                }]}]
            }
        }"#,
    )
    .expect("Codex hooks file parses");
    assert_eq!(file.hooks.event_count(), 1);
    assert_eq!(file.hooks.handler_count(), 1);
}

#[test]
fn codex_pre_tool_use_output_honours_nested_allow_and_deny() {
    let deny: Value = serde_json::from_str(
        r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"do not run"}}"#,
    )
    .unwrap();
    assert_eq!(
        parse_pre_tool_use_output(&deny).0.as_deref(),
        Some("do not run")
    );

    let rewrite: Value = serde_json::from_str(
        r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow","updatedInput":{"command":"echo safe"}}}"#,
    )
    .unwrap();
    assert_eq!(
        parse_pre_tool_use_output(&rewrite)
            .1
            .and_then(|value| value.get("command").cloned())
            .and_then(|value| value.as_str().map(str::to_string))
            .as_deref(),
        Some("echo safe")
    );

    // A deny with a blank reason is still a deny: the decision blocks the
    // call and a stand-in reason is supplied for the transcript.
    let blank_reason: Value = serde_json::from_str(
        r#"{"hookSpecificOutput":{"permissionDecision":"deny","permissionDecisionReason":" "}}"#,
    )
    .unwrap();
    assert_eq!(
        parse_pre_tool_use_output(&blank_reason).0.as_deref(),
        Some(DEFAULT_DENIAL_REASON)
    );

    let no_reason: Value =
        serde_json::from_str(r#"{"hookSpecificOutput":{"permissionDecision":"deny"}}"#).unwrap();
    assert_eq!(
        parse_pre_tool_use_output(&no_reason).0.as_deref(),
        Some(DEFAULT_DENIAL_REASON)
    );

    // An unrecognised decision still falls through without blocking.
    let unknown: Value =
        serde_json::from_str(r#"{"hookSpecificOutput":{"permissionDecision":"ask"}}"#).unwrap();
    assert_eq!(parse_pre_tool_use_output(&unknown), (None, None));
}

#[test]
fn legacy_top_level_deny_blocks_without_a_reason() {
    for raw in [
        r#"{"decision":"deny"}"#,
        r#"{"decision":"block","reason":"   "}"#,
    ] {
        let parsed: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(
            parse_pre_tool_use_output(&parsed).0.as_deref(),
            Some(DEFAULT_DENIAL_REASON),
            "{raw} must block"
        );
    }

    let allowed: Value = serde_json::from_str(r#"{"decision":"approve"}"#).unwrap();
    assert_eq!(parse_pre_tool_use_output(&allowed).0, None);
}
