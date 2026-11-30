use super::*;

#[tokio::test]
async fn codex_v2_mailbox_bursts_reserve_each_message_once_per_turn() {
    let (runtime, parent_thread_id, thread_root, team_root, mut started) =
        codex_v2_pending_runtime("mailbox-reservations").await;
    let parent_turn_id = start_pending_parent_turn(&runtime, &parent_thread_id, None).await;
    wait_for_inference_start(&mut started, &parent_thread_id).await;
    let spawned = runtime
        .execute_agent_control_tool(
            &parent_thread_id,
            &parent_turn_id,
            &control_call("spawn-mailbox", "spawn_agent"),
            serde_json::json!({
                "task_name": "mailbox_child",
                "message": "remain pending",
                "fork_turns": "none"
            }),
        )
        .await;
    assert!(!spawned.is_error, "{}", spawned.text);
    let child_thread_id = spawned.data["thread_id"].as_str().unwrap().to_string();
    let child_turn_id = spawned.data["turn_id"].as_str().unwrap().to_string();
    wait_for_inference_start(&mut started, &child_thread_id).await;
    let team_id = spawned.data["team_id"].as_str().unwrap().to_string();
    let member_id = spawned.data["member_id"].as_str().unwrap().to_string();

    runtime
        .queue_team_member_message(
            &parent_thread_id,
            &team_id,
            &member_id,
            "first burst message".to_string(),
        )
        .await
        .unwrap();
    runtime
        .queue_team_member_message(
            &parent_thread_id,
            &team_id,
            &member_id,
            "second burst message".to_string(),
        )
        .await
        .unwrap();

    let messages = super::mailbox_test_helpers::persisted_mailbox_messages(
        &runtime,
        &team_id,
        &child_thread_id,
        &child_turn_id,
        &["first burst message", "second burst message"],
    )
    .await;
    for payload in ["first burst message", "second burst message"] {
        let expected = format!(
            "Message Type: MESSAGE\nTask name: /root/mailbox_child\nSender: /root\nPayload:\n{payload}"
        );
        assert_eq!(
            messages
                .iter()
                .filter(|message| **message == expected)
                .count(),
            1,
            "each mailbox message is persisted once before acknowledgement"
        );
    }
    let team = runtime.read_team(&team_id).await.unwrap();

    interrupt_team_turns(&runtime, &team).await;
    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}

#[tokio::test]
async fn codex_v2_interrupt_followup_reclaims_reserved_mailbox_messages() {
    let (runtime, parent_thread_id, thread_root, team_root, mut started) =
        codex_v2_pending_runtime("interrupt-mailbox-handoff").await;
    let parent_turn_id = start_pending_parent_turn(&runtime, &parent_thread_id, None).await;
    wait_for_inference_start(&mut started, &parent_thread_id).await;
    let spawned = runtime
        .execute_agent_control_tool(
            &parent_thread_id,
            &parent_turn_id,
            &control_call("spawn-interrupt-mailbox", "spawn_agent"),
            serde_json::json!({
                "task_name": "interrupt_child",
                "message": "remain pending",
                "fork_turns": "none"
            }),
        )
        .await;
    assert!(!spawned.is_error, "{}", spawned.text);
    let child_thread_id = spawned.data["thread_id"].as_str().unwrap().to_string();
    let original_turn_id = spawned.data["turn_id"].as_str().unwrap().to_string();
    let team_id = spawned.data["team_id"].as_str().unwrap().to_string();
    let member_id = spawned.data["member_id"].as_str().unwrap().to_string();
    wait_for_inference_start(&mut started, &child_thread_id).await;

    runtime
        .queue_team_member_message(
            &parent_thread_id,
            &team_id,
            &member_id,
            "survive interrupt".to_string(),
        )
        .await
        .unwrap();
    assert_eq!(
        runtime
            .interrupt_team_member(&team_id, &member_id)
            .await
            .unwrap()
            .as_deref(),
        Some(original_turn_id.as_str())
    );
    let replacement_turn_id = runtime
        .followup_team_member(
            &parent_thread_id,
            &team_id,
            &member_id,
            "replacement assignment".to_string(),
        )
        .await
        .unwrap();
    assert_ne!(replacement_turn_id, original_turn_id);
    wait_for_inference_start(&mut started, &child_thread_id).await;

    let snapshot = runtime
        .load_thread(&child_thread_id)
        .await
        .unwrap()
        .expect("replacement child snapshot");
    let replacement_input = snapshot
        .turns
        .iter()
        .find(|turn| turn.turn_id == replacement_turn_id)
        .and_then(|turn| {
            turn.items.iter().find_map(|item| match item {
                TranscriptItem::UserMessage(message) => Some(message.text.as_str()),
                _ => None,
            })
        })
        .expect("replacement input");
    assert_eq!(
        replacement_input,
        "Message Type: MESSAGE\nTask name: /root/interrupt_child\nSender: /root\nPayload:\nsurvive interrupt\n\nMessage Type: NEW_TASK\nTask name: /root/interrupt_child\nSender: /root\nPayload:\nreplacement assignment"
    );
    let team = runtime.read_team(&team_id).await.unwrap();
    for text in ["survive interrupt", "replacement assignment"] {
        assert!(
            team.mailbox
                .iter()
                .any(|message| message.text == text && message.delivered),
            "replacement turn must acknowledge {text:?}"
        );
    }

    interrupt_team_turns(&runtime, &team).await;
    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}

#[tokio::test]
async fn codex_v2_full_history_child_treats_new_task_as_authoritative_assignment() {
    let (runtime, parent_thread_id, thread_root, team_root, mut started) =
        codex_v2_pending_runtime("typed-new-task-envelope").await;
    runtime
        .persist_turn_item(
            &parent_thread_id,
            &"historic-parent-orchestration".to_string(),
            &TranscriptItem::UserMessage(UserMessage::text(
                "Spawn final_probe and orchestrate the workers.",
            )),
        )
        .await
        .unwrap();
    let parent_turn_id = start_pending_parent_turn(&runtime, &parent_thread_id, None).await;
    wait_for_inference_start(&mut started, &parent_thread_id).await;

    let spawned = runtime
        .execute_agent_control_tool(
            &parent_thread_id,
            &parent_turn_id,
            &control_call("spawn-typed-child", "spawn_agent"),
            serde_json::json!({
                "task_name": "typed_child",
                "message": "Only audit typed envelope rendering; do not spawn subagents.",
                "agent_type": "release-audit",
                "fork_turns": "all"
            }),
        )
        .await;
    assert!(!spawned.is_error, "{}", spawned.text);
    let child_thread_id = spawned.data["thread_id"].as_str().unwrap().to_string();
    wait_for_inference_start(&mut started, &child_thread_id).await;

    let snapshot = runtime
        .load_thread(&child_thread_id)
        .await
        .unwrap()
        .expect("child snapshot");
    let user_messages = snapshot
        .events
        .iter()
        .filter_map(|envelope| match &envelope.event {
            RoderEvent::TranscriptItemAppended(event) => match event.item.as_ref() {
                Some(TranscriptItem::UserMessage(message)) => Some(message.text.as_str()),
                _ => None,
            },
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        user_messages.contains(&"Spawn final_probe and orchestrate the workers."),
        "forked parent request must remain available as history: {user_messages:?}"
    );
    assert_eq!(
        user_messages.last().copied(),
        Some(
            "Message Type: NEW_TASK\nTask name: /root/typed_child\nSender: /root\nPayload:\nOnly audit typed envelope rendering; do not spawn subagents."
        ),
        "the newest child input must be the typed authoritative assignment"
    );
    let metadata = runtime
        .load_thread_metadata(&child_thread_id)
        .await
        .unwrap()
        .expect("child metadata");
    let developer = metadata
        .developer_instructions
        .expect("child identity instructions");
    assert!(developer.contains("Forked conversation history is context only."));
    assert!(developer.contains("`Message Type: NEW_TASK` is the authoritative current assignment"));
    assert!(developer.contains("Do not repeat or continue parent orchestration"));
    assert!(developer.contains("Your assigned agent type is \"release-audit\"."));

    let team = runtime
        .read_team(spawned.data["team_id"].as_str().unwrap())
        .await
        .unwrap();
    interrupt_team_turns(&runtime, &team).await;
    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}

#[tokio::test]
async fn codex_v2_nested_children_inherit_live_authority_with_one_direct_parent_identity() {
    let (runtime, parent_thread_id, thread_root, team_root, mut started) =
        codex_v2_pending_runtime("live-developer-authority").await;
    let parent_turn_id = start_pending_parent_turn(
        &runtime,
        &parent_thread_id,
        Some(("live bundle authority", "host turn authority")),
    )
    .await;
    wait_for_inference_start(&mut started, &parent_thread_id).await;
    let child = runtime
        .execute_agent_control_tool(
            &parent_thread_id,
            &parent_turn_id,
            &control_call("spawn-child", "spawn_agent"),
            serde_json::json!({
                "task_name": "child",
                "message": "remain pending",
                "fork_turns": "none"
            }),
        )
        .await;
    assert!(!child.is_error, "{}", child.text);
    let child_thread_id = child.data["thread_id"].as_str().unwrap().to_string();
    let child_turn_id = child.data["turn_id"].as_str().unwrap().to_string();
    wait_for_inference_start(&mut started, &child_thread_id).await;
    let child_context = runtime
        .active_turn_contexts
        .read()
        .await
        .get(&child_turn_id)
        .cloned()
        .expect("child live context");
    assert_eq!(
        child_context.instructions.developer.as_deref(),
        Some("live bundle authority")
    );
    assert_eq!(
        child_context.developer_context.as_deref(),
        Some("host turn authority")
    );

    let grandchild = runtime
        .execute_agent_control_tool(
            &child_thread_id,
            &child_turn_id,
            &control_call("spawn-grandchild", "spawn_agent"),
            serde_json::json!({
                "task_name": "grandchild",
                "message": "remain pending",
                "agent_type": "reviewer",
                "fork_turns": "none"
            }),
        )
        .await;
    assert!(!grandchild.is_error, "{}", grandchild.text);
    let grandchild_thread_id = grandchild.data["thread_id"].as_str().unwrap();
    let grandchild_turn_id = grandchild.data["turn_id"].as_str().unwrap();
    wait_for_inference_start(&mut started, &grandchild_thread_id.to_string()).await;
    let grandchild_metadata = runtime
        .load_thread_metadata(grandchild_thread_id)
        .await
        .unwrap()
        .expect("grandchild metadata");
    let developer = grandchild_metadata
        .developer_instructions
        .expect("grandchild developer instructions");
    assert!(developer.contains("parent developer contract"));
    assert!(developer.contains("at /root/child/grandchild"));
    assert!(developer.contains("direct parent is /root/child"));
    assert!(developer.contains("findings to /root/child"));
    assert_eq!(developer.matches("<roder-subagent-identity>").count(), 1);
    assert!(!developer.contains("at /root/child."));

    runtime
        .queue_team_member_message(
            &child_thread_id,
            grandchild.data["team_id"].as_str().unwrap(),
            grandchild.data["member_id"].as_str().unwrap(),
            "nested coordination".to_string(),
        )
        .await
        .unwrap();
    let messages = super::mailbox_test_helpers::persisted_mailbox_messages(
        &runtime,
        grandchild.data["team_id"].as_str().unwrap(),
        grandchild_thread_id,
        grandchild_turn_id,
        &["nested coordination"],
    )
    .await;
    assert_eq!(messages.iter().filter(|message| message.as_str() == "Message Type: MESSAGE\nTask name: /root/child/grandchild\nSender: /root/child\nPayload:\nnested coordination").count(), 1);

    let team_id = child.data["team_id"].as_str().unwrap();
    let child_member_id = child.data["member_id"].as_str().unwrap();
    assert_eq!(
        runtime
            .interrupt_team_member(team_id, child_member_id)
            .await
            .unwrap()
            .as_deref(),
        Some(child_turn_id.as_str())
    );
    let resumed_child_turn_id = runtime
        .followup_team_member(
            &parent_thread_id,
            team_id,
            child_member_id,
            "second assignment".to_string(),
        )
        .await
        .unwrap();
    assert_ne!(resumed_child_turn_id, child_turn_id);
    wait_for_inference_start(&mut started, &child_thread_id).await;
    let resumed_context = runtime
        .active_turn_contexts
        .read()
        .await
        .get(&resumed_child_turn_id)
        .cloned()
        .expect("resumed child live context");
    assert_eq!(
        resumed_context.instructions.developer.as_deref(),
        Some("live bundle authority")
    );
    assert_eq!(
        resumed_context.developer_context.as_deref(),
        Some("host turn authority")
    );
    let resumed_selection = runtime
        .active_turn_selections
        .read()
        .await
        .get(&resumed_child_turn_id)
        .cloned();
    assert_eq!(
        resumed_selection,
        Some(ModelSelectionMode::manual(
            PROVIDER_CODEX,
            "gpt-5.6-sol",
            Some(REASONING_ULTRA.to_string()),
        ))
    );

    let team = runtime
        .read_team(child.data["team_id"].as_str().unwrap())
        .await
        .unwrap();
    assert!(
        runtime
            .team_member_turn_contexts
            .lock()
            .await
            .contains_key(&child_thread_id),
        "reusable child authority must remain retained between turns"
    );
    interrupt_team_turns(&runtime, &team).await;
    assert!(runtime.cleanup_team(&team.id, true).await.unwrap());
    let retained_contexts = runtime.team_member_turn_contexts.lock().await;
    assert!(!retained_contexts.contains_key(&child_thread_id));
    assert!(!retained_contexts.contains_key(grandchild_thread_id));
    drop(retained_contexts);
    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}
