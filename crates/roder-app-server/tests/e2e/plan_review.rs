use super::*;

#[tokio::test]
async fn thread_exit_plan_resolves_pending_request() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    runtime
        .set_policy_mode(PolicyMode::Plan, Some("test setup".to_string()))
        .await
        .unwrap();
    let client = start_server_with(runtime.clone());
    let mut events = client.subscribe_events();
    let mut notifications = client.subscribe_notifications();

    runtime
        .record_pending_plan_exit(PendingPlanExit::new(
            "thread-plan".to_string(),
            "turn-plan".to_string(),
            "exit-plan-1".to_string(),
            PolicyMode::Default,
            Some("Implement approved edits".to_string()),
            vec!["edit files".to_string(), "run tests".to_string()],
        ))
        .await;

    let requested_notification = wait_for_notification(
        &mut notifications,
        "thread/planExitRequested",
        Some("thread-plan"),
    )
    .await;
    assert_eq!(requested_notification.params["requestId"], "exit-plan-1");
    assert_eq!(requested_notification.params["targetMode"], "default");
    assert_eq!(
        requested_notification.params["planSummary"],
        "Implement approved edits"
    );
    assert_eq!(requested_notification.params["nextSteps"][0], "edit files");

    let state: ThreadStateResult = request(&client, "thread/state", None).await;
    assert_eq!(
        state
            .pending_plan_exit
            .as_ref()
            .map(|pending| pending.request_id.as_str()),
        Some("exit-plan-1")
    );
    assert_eq!(
        state
            .pending_plan_exit
            .as_ref()
            .and_then(|pending| pending.next_steps.first())
            .map(String::as_str),
        Some("edit files")
    );

    let resolved: ThreadExitPlanResult = rpc_expect_ok(
        &client,
        "thread/exit_plan",
        ThreadExitPlanParams {
            request_id: "exit-plan-1".to_string(),
            approved: true,
        },
    )
    .await;
    assert!(resolved.resolved);
    assert_eq!(resolved.mode, PolicyMode::Default);

    let resolved_notification = wait_for_notification(
        &mut notifications,
        "thread/planExitResolved",
        Some("thread-plan"),
    )
    .await;
    assert_eq!(resolved_notification.params["requestId"], "exit-plan-1");
    assert_eq!(resolved_notification.params["approved"], true);
    assert_eq!(resolved_notification.params["resolvedMode"], "default");

    let state: ThreadStateResult = request(&client, "thread/state", None).await;
    assert_eq!(state.mode, PolicyMode::Default);
    assert!(state.pending_plan_exit.is_none());

    let mut saw_resolved = false;
    for _ in 0..8 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::PolicyExitPlanResolved(event) = envelope.event {
            saw_resolved = event.request_id == "exit-plan-1" && event.approved;
            break;
        }
    }
    assert!(saw_resolved);
}

#[tokio::test]
async fn thread_exit_plan_timeout_rejects_late_approval() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    runtime
        .set_policy_mode(PolicyMode::Plan, Some("test setup".to_string()))
        .await
        .unwrap();
    runtime
        .record_pending_plan_exit(PendingPlanExit {
            thread_id: "thread-plan".to_string(),
            turn_id: "turn-plan".to_string(),
            request_id: "exit-plan-expired".to_string(),
            target_mode: PolicyMode::Default,
            plan_summary: Some("Expired plan".to_string()),
            next_steps: Vec::new(),
            requested_at: OffsetDateTime::now_utc() - time::Duration::minutes(20),
            expires_at: Some(OffsetDateTime::now_utc() - time::Duration::seconds(1)),
        })
        .await;
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();

    let resolved: ThreadExitPlanResult = rpc_expect_ok(
        &client,
        "thread/exit_plan",
        ThreadExitPlanParams {
            request_id: "exit-plan-expired".to_string(),
            approved: true,
        },
    )
    .await;
    assert!(resolved.resolved);
    assert_eq!(resolved.mode, PolicyMode::Plan);

    let state: ThreadStateResult = request(&client, "thread/state", None).await;
    assert_eq!(state.mode, PolicyMode::Plan);
    assert!(state.pending_plan_exit.is_none());

    let mut saw_timeout_rejection = false;
    for _ in 0..8 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::PolicyExitPlanResolved(event) = envelope.event {
            saw_timeout_rejection = event.request_id == "exit-plan-expired" && !event.approved;
            break;
        }
    }
    assert!(saw_timeout_rejection);
}

#[tokio::test]
async fn plan_review_and_hunk_methods_round_trip_through_thread_events() {
    let store: Arc<dyn ThreadStoreFactory> = Arc::new(RecordingThreadStoreFactory::default());
    let workspace =
        std::env::temp_dir().join(format!("roder-plan-review-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(workspace.join("src")).unwrap();
    std::fs::write(workspace.join("src/lib.rs"), "new\n").unwrap();
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(store);
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                workspace: Some(workspace.display().to_string()),
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime.clone());
    let mut notifications = client.subscribe_notifications();

    let thread_start = start_thread(&client).await;
    let now = OffsetDateTime::now_utc();
    let review = PlanReview {
        id: "review-1".to_string(),
        thread_id: thread_start.thread.id.clone(),
        turn_id: "turn-1".to_string(),
        status: PlanReviewStatus::AwaitingReview,
        title: "Review plan".to_string(),
        markdown: "- edit src/lib.rs".to_string(),
        steps: Vec::new(),
        comments: Vec::new(),
        rewrites: Vec::new(),
        created_at: now,
        updated_at: now,
    };
    runtime
        .emit(roder_api::events::RoderEvent::PlanReviewCreated(
            roder_api::events::PlanReviewCreated {
                review,
                timestamp: now,
            },
        ))
        .await;
    runtime
        .emit(roder_api::events::RoderEvent::HunkRecorded(
            roder_api::events::HunkRecorded {
                hunk: HunkRecord {
                    id: "hunk-1".to_string(),
                    thread_id: thread_start.thread.id.clone(),
                    turn_id: "turn-1".to_string(),
                    path: "src/lib.rs".to_string(),
                    old_start: 1,
                    old_lines: 1,
                    new_start: 1,
                    new_lines: 1,
                    diff: vec![
                        HunkDiffLine {
                            kind: HunkDiffLineKind::Removed,
                            text: "old".to_string(),
                            old_line: Some(1),
                            new_line: None,
                        },
                        HunkDiffLine {
                            kind: HunkDiffLineKind::Added,
                            text: "new".to_string(),
                            old_line: None,
                            new_line: Some(1),
                        },
                    ],
                    tool_call_id: "tool-1".to_string(),
                    tool_name: "apply_patch".to_string(),
                    plan_review_id: Some("review-1".to_string()),
                    plan_step_id: None,
                    timeline_event_id: None,
                    checkpoint_id: None,
                    rollback: HunkRollbackState::Available,
                    reverse_patch: Some("*** Begin Patch\n".to_string()),
                    created_at: now,
                },
                timestamp: now,
            },
        ))
        .await;

    let comment: PlanReviewCommentResult = rpc_expect_ok(
        &client,
        "plan/review/comment",
        PlanReviewCommentParams {
            thread_id: thread_start.thread.id.clone(),
            review_id: "review-1".to_string(),
            anchor: PlanCommentAnchor::Hunk {
                hunk_id: "hunk-1".to_string(),
            },
            body: "Looks good.".to_string(),
        },
    )
    .await;
    assert_eq!(comment.comment.body, "Looks good.");
    let notification =
        wait_for_notification(&mut notifications, "plan/reviewCommentAdded", None).await;
    assert_eq!(notification.params["reviewId"], "review-1");

    let _: roder_protocol::PlanReviewApproveResult = rpc_expect_ok(
        &client,
        "plan/review/approve",
        PlanReviewApproveParams {
            thread_id: thread_start.thread.id.clone(),
            review_id: "review-1".to_string(),
        },
    )
    .await;
    let read: PlanReviewReadResult = rpc_expect_ok(
        &client,
        "plan/review/read",
        PlanReviewReadParams {
            thread_id: thread_start.thread.id.clone(),
            review_id: "review-1".to_string(),
        },
    )
    .await;
    let read_review = read.review.unwrap();
    assert_eq!(read_review.status, PlanReviewStatus::Approved);
    assert_eq!(read_review.comments.len(), 1);

    let list: HunkListResult = rpc_expect_ok(
        &client,
        "hunk/list",
        HunkListParams {
            thread_id: thread_start.thread.id.clone(),
            turn_id: Some("turn-1".to_string()),
            review_id: Some("review-1".to_string()),
        },
    )
    .await;
    assert_eq!(list.hunks.len(), 1);

    let page: HunkReadResult = rpc_expect_ok(
        &client,
        "hunk/read",
        HunkReadParams {
            thread_id: thread_start.thread.id.clone(),
            hunk_id: "hunk-1".to_string(),
            offset: 0,
            limit: Some(1),
        },
    )
    .await;
    assert_eq!(page.page.unwrap().next_offset, Some(1));

    let rollback: HunkRollbackResult = rpc_expect_ok(
        &client,
        "hunk/rollback",
        HunkRollbackParams {
            thread_id: thread_start.thread.id,
            hunk_id: "hunk-1".to_string(),
            confirmed: true,
        },
    )
    .await;
    assert!(rollback.rolled_back);
    assert_eq!(
        std::fs::read_to_string(workspace.join("src/lib.rs")).unwrap(),
        "old\n"
    );
    let _ = std::fs::remove_dir_all(workspace);
}
