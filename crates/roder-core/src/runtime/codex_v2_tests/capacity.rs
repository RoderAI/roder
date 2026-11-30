use super::*;

#[tokio::test]
async fn codex_v2_child_inherits_live_parent_model_and_ultra_reasoning() {
    let (runtime, parent_thread_id, thread_root, team_root) =
        codex_v2_team_runtime("inherits-selection").await;
    let parent_turn_id = "active-parent-turn".to_string();
    runtime.active_turn_selections.write().await.insert(
        parent_turn_id.clone(),
        ModelSelectionMode::manual(
            roder_api::catalog::PROVIDER_CODEX,
            "gpt-5.6-terra",
            Some(REASONING_ULTRA.to_string()),
        ),
    );
    runtime
        .persist_turn_item(
            &parent_thread_id,
            &"historic-turn".to_string(),
            &TranscriptItem::UserMessage(UserMessage::text("inherited parent context")),
        )
        .await
        .unwrap();

    let team = runtime
        .spawn_team_member_for_caller(
            &parent_thread_id,
            &parent_turn_id,
            TeamMemberStartRequest {
                name: "Inherited child".to_string(),
                model_provider: None,
                model: None,
            },
            None,
            "all".to_string(),
            None,
        )
        .await
        .unwrap();
    let child = team.members.last().unwrap();
    let metadata = runtime
        .load_thread_metadata(&child.thread_id)
        .await
        .unwrap()
        .expect("persisted child metadata");

    assert_eq!(runtime.status().await.default_provider, PROVIDER_MOCK);
    assert_eq!(runtime.status().await.default_model, "mock");
    assert_eq!(
        metadata.selection_mode,
        Some(ModelSelectionMode::manual(
            roder_api::catalog::PROVIDER_CODEX,
            "gpt-5.6-terra",
            Some(REASONING_ULTRA.to_string()),
        ))
    );
    assert_eq!(metadata.provider.as_deref(), Some("codex"));
    assert_eq!(metadata.model.as_deref(), Some("gpt-5.6-terra"));
    assert_eq!(metadata.workspace_id.as_deref(), Some("workspace-test"));
    assert_eq!(metadata.root_id.as_deref(), Some("root-test"));
    assert_eq!(metadata.tool_allowlist, vec!["read".to_string()]);
    assert!(
        metadata
            .developer_instructions
            .as_deref()
            .is_some_and(|instructions| {
                instructions.contains("parent developer contract")
                    && instructions.contains("long-lived collaboration subagent")
            })
    );
    assert_eq!(metadata.parent_thread_id.as_ref(), Some(&parent_thread_id));
    assert_eq!(child.parent_thread_id.as_ref(), Some(&parent_thread_id));
    assert_eq!(child.agent_path.as_deref(), Some("/root/Inherited child"));
    let child_snapshot = runtime
        .load_thread(&child.thread_id)
        .await
        .unwrap()
        .expect("child snapshot");
    assert!(child_snapshot.events.iter().any(|envelope| {
        matches!(
            &envelope.event,
            RoderEvent::TranscriptItemAppended(event)
                if matches!(
                    event.item.as_ref(),
                    Some(TranscriptItem::UserMessage(message))
                        if message.text == "inherited parent context"
                )
        )
    }));

    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}

#[tokio::test]
async fn codex_v2_recursive_spawns_share_the_four_resident_thread_cap() {
    let (runtime, parent_thread_id, thread_root, team_root) =
        codex_v2_team_runtime("recursive-cap").await;
    let test_turn_id = "recursive-test-turn".to_string();

    let first = runtime
        .spawn_team_member_for_caller(
            &parent_thread_id,
            &test_turn_id,
            TeamMemberStartRequest {
                name: "First".to_string(),
                model_provider: None,
                model: None,
            },
            None,
            "all".to_string(),
            None,
        )
        .await
        .unwrap();
    let first_child = first.members.last().unwrap().thread_id.clone();
    let first_member_id = first.members.last().unwrap().id.clone();
    runtime
        .teams
        .update_member(&first.id, &first_member_id, |member| {
            member.status = TeamMemberStatus::Running;
            member.current_turn_id = Some("recursive-first-turn".to_string());
        })
        .await
        .unwrap();
    register_test_active_turn(&runtime, &first_child, "recursive-first-turn").await;
    let second = runtime
        .spawn_team_member_for_caller(
            &first_child,
            &test_turn_id,
            TeamMemberStartRequest {
                name: "Recursive second".to_string(),
                model_provider: None,
                model: None,
            },
            None,
            "all".to_string(),
            None,
        )
        .await
        .unwrap();
    let second_child = second.members.last().unwrap().thread_id.clone();
    let second_member_id = second.members.last().unwrap().id.clone();
    runtime
        .teams
        .update_member(&second.id, &second_member_id, |member| {
            member.status = TeamMemberStatus::Running;
            member.current_turn_id = Some("recursive-second-turn".to_string());
        })
        .await
        .unwrap();
    register_test_active_turn(&runtime, &second_child, "recursive-second-turn").await;
    let listed = runtime
        .execute_agent_control_tool(
            &first_child,
            &"list-turn".to_string(),
            &ToolCallCompleted {
                id: "list-from-child".to_string(),
                name: "list_agents".to_string(),
                arguments: "{}".to_string(),
            },
            serde_json::json!({}),
        )
        .await;
    assert!(!listed.is_error, "child list failed: {}", listed.text);
    assert!(
        listed.data["agents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|agent| agent["thread_id"] == second_child),
        "a recursive caller must see the agent it spawned"
    );

    let third = runtime
        .spawn_team_member_for_caller(
            &second_child,
            &test_turn_id,
            TeamMemberStartRequest {
                name: "Recursive third".to_string(),
                model_provider: None,
                model: None,
            },
            None,
            "all".to_string(),
            None,
        )
        .await
        .unwrap();
    let third_child = third.members.last().unwrap().thread_id.clone();
    let third_member_id = third.members.last().unwrap().id.clone();
    runtime
        .teams
        .update_member(&third.id, &third_member_id, |member| {
            member.status = TeamMemberStatus::Running;
            member.current_turn_id = Some("recursive-third-turn".to_string());
        })
        .await
        .unwrap();
    register_test_active_turn(&runtime, &third_child, "recursive-third-turn").await;

    assert_eq!(first.id, second.id);
    assert_eq!(second.id, third.id);
    assert_eq!(third.members.len(), CODEX_V2_MAX_RESIDENT_TEAM_THREADS);
    let error = runtime
        .spawn_team_member_for_caller(
            &third_child,
            &test_turn_id,
            TeamMemberStartRequest {
                name: "Over the cap".to_string(),
                model_provider: None,
                model: None,
            },
            None,
            "all".to_string(),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains(
            "agent thread limit reached for this Codex V2 team: maximum 4 resident threads"
        ),
        "unexpected cap error: {error}"
    );
    let teams = runtime.list_teams().await;
    assert_eq!(teams.len(), 1, "recursive spawn must not create a new team");
    assert_eq!(teams[0].members.len(), CODEX_V2_MAX_RESIDENT_TEAM_THREADS);

    let interrupted = runtime
        .execute_agent_control_tool(
            &first_child,
            &"interrupt-turn".to_string(),
            &ToolCallCompleted {
                id: "interrupt-from-child".to_string(),
                name: "interrupt_agent".to_string(),
                arguments: serde_json::json!({ "target": &second_child }).to_string(),
            },
            serde_json::json!({ "target": &second_child }),
        )
        .await;
    assert!(
        !interrupted.is_error,
        "child interrupt failed: {}",
        interrupted.text
    );
    let replacement = runtime
        .spawn_team_member_for_caller(
            &third_child,
            &test_turn_id,
            TeamMemberStartRequest {
                name: "Replacement after close".to_string(),
                model_provider: None,
                model: None,
            },
            None,
            "all".to_string(),
            None,
        )
        .await
        .unwrap();
    assert_eq!(replacement.id, third.id);
    let replacement_member_id = replacement.members.last().unwrap().id.clone();
    runtime
        .teams
        .update_member(&replacement.id, &replacement_member_id, |member| {
            member.status = TeamMemberStatus::Running;
            member.current_turn_id = Some("recursive-replacement-turn".to_string());
        })
        .await
        .unwrap();
    let replacement_thread_id = replacement.members.last().unwrap().thread_id.clone();
    register_test_active_turn(
        &runtime,
        &replacement_thread_id,
        "recursive-replacement-turn",
    )
    .await;
    let replacement = runtime.read_team(&replacement.id).await.unwrap();
    assert_eq!(
        replacement.members.len(),
        CODEX_V2_MAX_RESIDENT_TEAM_THREADS + 1
    );
    assert_eq!(
        1 + replacement
            .members
            .iter()
            .filter(|member| {
                member.role != roder_api::teams::TeamMemberRole::Lead
                    && member.status == TeamMemberStatus::Running
            })
            .count(),
        CODEX_V2_MAX_RESIDENT_TEAM_THREADS
    );

    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}

#[tokio::test]
async fn codex_v2_rejects_nesting_beyond_five_before_creating_state() {
    let (runtime, parent_thread_id, thread_root, team_root) =
        codex_v2_team_runtime("nesting-depth").await;
    let test_turn_id = "nesting-depth-turn".to_string();
    let mut caller_thread_id = parent_thread_id;
    let mut expected_path = "/root".to_string();
    let mut team_id = None;

    for depth in 1..=CODEX_V2_MAX_AGENT_DEPTH {
        let task_name = format!("level_{depth}");
        let team = runtime
            .spawn_team_member_for_caller(
                &caller_thread_id,
                &test_turn_id,
                TeamMemberStartRequest {
                    name: task_name.clone(),
                    model_provider: None,
                    model: None,
                },
                None,
                "none".to_string(),
                None,
            )
            .await
            .unwrap();
        expected_path.push('/');
        expected_path.push_str(&task_name);
        let child = team.members.last().unwrap();
        assert_eq!(child.agent_path.as_deref(), Some(expected_path.as_str()));
        caller_thread_id = child.thread_id.clone();
        team_id = Some(team.id);
    }

    let team_id = team_id.unwrap();
    let members_before = runtime.read_team(&team_id).await.unwrap().members.len();
    let threads_before = runtime.list_threads().await.unwrap().len();
    let error = runtime
        .spawn_team_member_for_caller(
            &caller_thread_id,
            &test_turn_id,
            TeamMemberStartRequest {
                name: "level_6".to_string(),
                model_provider: None,
                model: None,
            },
            None,
            "none".to_string(),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("agent nesting depth limit reached: maximum 5 levels below /root"),
        "unexpected nesting error: {error}"
    );
    assert_eq!(
        runtime.read_team(&team_id).await.unwrap().members.len(),
        members_before,
        "rejected nesting must not append a team member"
    );
    assert_eq!(
        runtime.list_threads().await.unwrap().len(),
        threads_before,
        "rejected nesting must not create an orphan thread"
    );

    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}

#[tokio::test]
async fn codex_v2_concurrent_spawns_reserve_capacity_through_initial_turn_start() {
    let (runtime, parent_thread_id, thread_root, team_root, _started) =
        codex_v2_pending_runtime("atomic-spawn-capacity").await;
    let parent_turn_id = start_pending_parent_turn(&runtime, &parent_thread_id, None).await;

    let results = futures::future::join_all((0..4).map(|index| {
        let runtime = Arc::clone(&runtime);
        let parent_thread_id = parent_thread_id.clone();
        let parent_turn_id = parent_turn_id.clone();
        async move {
            let task_name = format!("child_{index}");
            runtime
                .execute_agent_control_tool(
                    &parent_thread_id,
                    &parent_turn_id,
                    &control_call(&format!("spawn-{index}"), "spawn_agent"),
                    serde_json::json!({
                        "task_name": task_name,
                        "message": "remain pending",
                        "fork_turns": "none"
                    }),
                )
                .await
        }
    }))
    .await;
    assert_eq!(results.iter().filter(|result| !result.is_error).count(), 3);
    assert_eq!(results.iter().filter(|result| result.is_error).count(), 1);
    assert!(
        results
            .iter()
            .filter(|result| result.is_error)
            .all(|result| {
                result.text.contains("agent thread limit reached")
                    || result
                        .data
                        .to_string()
                        .contains("agent thread limit reached")
            })
    );

    let team = runtime
        .list_teams()
        .await
        .into_iter()
        .find(|team| team.lead_thread_id == parent_thread_id)
        .expect("implicit V2 team");
    let lead = team
        .members
        .iter()
        .find(|member| member.role == roder_api::teams::TeamMemberRole::Lead)
        .unwrap();
    assert_eq!(lead.status, TeamMemberStatus::Running);
    assert_eq!(lead.current_turn_id.as_ref(), Some(&parent_turn_id));
    assert_eq!(
        team.members
            .iter()
            .filter(|member| member.role != roder_api::teams::TeamMemberRole::Lead)
            .count(),
        3
    );
    assert_eq!(
        team.members
            .iter()
            .filter(|member| {
                member.role != roder_api::teams::TeamMemberRole::Lead
                    && member.status == TeamMemberStatus::Running
                    && member.current_turn_id.is_some()
            })
            .count(),
        3
    );

    interrupt_team_turns(&runtime, &team).await;
    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}
