use super::*;

#[tokio::test]
async fn team_methods_start_list_read_message_and_cleanup() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();

    let started: TeamStartResult = rpc_expect_ok(
        &client,
        "team/start",
        TeamStartParams {
            lead_thread_id: None,
            display_mode: Some(roder_api::teams::AgentTeamDisplayMode::InProcess),
            members: vec![TeamStartMemberParams {
                name: "Builder".to_string(),
                model_provider: None,
                model: None,
            }],
        },
    )
    .await;
    assert_eq!(started.team.members.len(), 2);
    assert_eq!(started.team.members[1].name, "Builder");

    let team_started = wait_for_notification(&mut notifications, "team/started", None).await;
    assert_eq!(team_started.params["team"]["id"], started.team.id);

    let listed: TeamListResult =
        rpc_expect_ok(&client, "team/list", TeamListParams { limit: None }).await;
    assert!(listed.data.iter().any(|team| team.id == started.team.id));

    let added: TeamMemberStartResult = rpc_expect_ok(
        &client,
        "team/member/start",
        TeamMemberStartParams {
            team_id: started.team.id.clone(),
            name: "Reviewer".to_string(),
            model_provider: None,
            model: None,
        },
    )
    .await;
    assert_eq!(added.member.name, "Reviewer");

    let member_id = started.team.members[1].id.clone();
    let turn: TeamMemberMessageResult = rpc_expect_ok(
        &client,
        "team/member/message",
        TeamMemberMessageParams {
            team_id: started.team.id.clone(),
            member_id: member_id.clone(),
            text: "build it".to_string(),
            expected_turn_id: None,
        },
    )
    .await;
    assert!(!turn.turn_id.is_empty());
    let delta = wait_for_notification(&mut notifications, "team/member/messageDelta", None).await;
    assert_eq!(delta.params["teamId"], started.team.id);
    assert_eq!(delta.params["memberId"], member_id);
    assert_eq!(delta.params["turnId"], turn.turn_id);
    assert!(
        delta.params["delta"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    let completed = wait_for_notification(&mut notifications, "team/member/completed", None).await;
    assert_eq!(completed.params["teamId"], started.team.id);
    assert_eq!(completed.params["memberId"], member_id);
    assert_eq!(completed.params["turnId"], turn.turn_id);
    assert_eq!(completed.params["status"], "completed");
    assert!(
        completed.params["finalMessage"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert!(completed.params.get("error").is_none());

    let read: TeamReadResult = rpc_expect_ok(
        &client,
        "team/read",
        TeamReadParams {
            team_id: started.team.id.clone(),
        },
    )
    .await;
    assert!(read.team.is_some());
    assert_eq!(read.messages.len(), 1);
    assert_eq!(read.messages[0].to_member_id, member_id);
    assert_eq!(
        read.messages[0].kind,
        roder_api::teams::TeamMailboxMessageKind::NewTask
    );
    assert_eq!(read.messages[0].text, "build it");

    let cleanup: TeamCleanupResult = rpc_expect_ok(
        &client,
        "team/cleanup",
        TeamCleanupParams {
            team_id: started.team.id.clone(),
            force: true,
        },
    )
    .await;
    assert!(cleanup.cleaned);
}

#[tokio::test]
async fn team_member_interrupt_targets_only_requested_member() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let started: TeamStartResult = rpc_expect_ok(
        &client,
        "team/start",
        TeamStartParams {
            lead_thread_id: None,
            display_mode: Some(roder_api::teams::AgentTeamDisplayMode::InProcess),
            members: vec![
                TeamStartMemberParams {
                    name: "A".to_string(),
                    model_provider: None,
                    model: None,
                },
                TeamStartMemberParams {
                    name: "B".to_string(),
                    model_provider: None,
                    model: None,
                },
            ],
        },
    )
    .await;
    let member_a = started.team.members[1].id.clone();
    let member_b = started.team.members[2].id.clone();

    let turn_a: TeamMemberMessageResult = rpc_expect_ok(
        &client,
        "team/member/message",
        TeamMemberMessageParams {
            team_id: started.team.id.clone(),
            member_id: member_a.clone(),
            text: "wait a".to_string(),
            expected_turn_id: None,
        },
    )
    .await;
    let turn_b: TeamMemberMessageResult = rpc_expect_ok(
        &client,
        "team/member/message",
        TeamMemberMessageParams {
            team_id: started.team.id.clone(),
            member_id: member_b.clone(),
            text: "wait b".to_string(),
            expected_turn_id: None,
        },
    )
    .await;

    let interrupted: TeamMemberInterruptResult = rpc_expect_ok(
        &client,
        "team/member/interrupt",
        TeamMemberInterruptParams {
            team_id: started.team.id.clone(),
            member_id: member_a.clone(),
            turn_id: Some(turn_a.turn_id.clone()),
        },
    )
    .await;
    assert!(interrupted.interrupted);
    assert_eq!(
        interrupted.turn_id.as_deref(),
        Some(turn_a.turn_id.as_str())
    );

    let read: TeamReadResult = rpc_expect_ok(
        &client,
        "team/read",
        TeamReadParams {
            team_id: started.team.id.clone(),
        },
    )
    .await;
    let team = read.team.unwrap();
    let member_a_status = team
        .members
        .iter()
        .find(|member| member.id == member_a)
        .unwrap()
        .status;
    let member_b_state = team
        .members
        .iter()
        .find(|member| member.id == member_b)
        .unwrap();
    assert_eq!(
        member_a_status,
        roder_api::teams::TeamMemberStatus::Interrupted
    );
    assert_eq!(
        member_b_state.current_turn_id.as_deref(),
        Some(turn_b.turn_id.as_str())
    );
    assert_eq!(
        member_b_state.status,
        roder_api::teams::TeamMemberStatus::Running
    );
}

#[tokio::test]
async fn team_split_pane_only_methods_return_precise_headless_error() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);

    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("team/pane/focus")),
            method: "team/pane/focus".to_string(),
            params: Some(serde_json::json!({ "teamId": "team", "memberId": "member" })),
        })
        .await;
    let err = res.error.unwrap();
    assert_eq!(err.code, -32601);
    assert!(err.message.contains("split-pane TUI backend"));
    assert_eq!(
        err.data.unwrap()["supportedAlternative"],
        "team/member/focus"
    );
}
