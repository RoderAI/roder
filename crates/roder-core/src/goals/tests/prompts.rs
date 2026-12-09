use roder_api::policy_mode::PolicyMode;

use super::*;
use crate::goals::prompts as goal_prompts;

async fn developer_instructions(runtime: &Runtime, thread_id: &ThreadId) -> String {
    runtime
        .goals
        .apply_goal_instructions(thread_id, InstructionBundle::default(), PolicyMode::Bypass)
        .await
        .unwrap()
        .developer
        .unwrap()
}

#[tokio::test]
async fn goal_developer_instructions_stay_byte_stable_across_usage_updates() {
    let runtime = runtime();
    let thread_id = "goal-stable-instructions".to_string();
    runtime
        .goals
        .create_thread_goal(&thread_id, "Ship feature X".into(), Some(1_000_000))
        .await
        .unwrap();
    let before = developer_instructions(&runtime, &thread_id).await;
    let goal = runtime
        .goals
        .account_turn_usage(&thread_id, 12_345, Duration::seconds(7))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(goal.status, ThreadGoalStatus::Active);
    assert_eq!(goal.tokens_used, 12_345);
    let after = developer_instructions(&runtime, &thread_id).await;

    let distinct: std::collections::HashSet<&str> =
        [before.as_str(), after.as_str()].into_iter().collect();
    assert_eq!(
        distinct.len(),
        1,
        "developer instructions changed with usage"
    );
    assert!(after.contains("- Token budget: 1000000\n"));
    assert!(after.contains("call get_goal"));
    assert!(!after.contains("Tokens used"));
    assert!(!after.contains("Tokens remaining"));
    assert!(!after.contains("12345"));

    // The automatic-turn message is appended once, so it keeps a live snapshot.
    let message = continuation_prompt(&goal);
    assert!(message.contains(
        "Budget:\n- Tokens used: 12345\n- Token budget: 1000000\n- Tokens remaining: 987655\n\nWork from evidence:"
    ));
}

#[tokio::test]
async fn goal_budget_limit_developer_copy_omits_live_usage() {
    let runtime = runtime();
    let thread_id = "goal-budget-limit-copy".to_string();
    runtime
        .goals
        .create_thread_goal(&thread_id, "Spend budget".into(), Some(10))
        .await
        .unwrap();
    let goal = runtime
        .goals
        .account_turn_usage(&thread_id, 11, Duration::seconds(7))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(goal.status, ThreadGoalStatus::BudgetLimited);

    let developer = goal_prompts::budget_limit_instructions(&goal);
    assert!(developer.contains("Budget:\n- Token budget: 10\n- Live usage: call get_goal"));
    assert!(!developer.contains("Time spent pursuing goal"));
    assert!(!developer.contains("Tokens used"));

    let steer = goal_prompts::budget_limit_prompt(&goal);
    assert!(steer.contains(
        "Budget:\n- Time spent pursuing goal: 7 seconds\n- Tokens used: 11\n- Token budget: 10\n\nThe system has marked"
    ));
}

#[test]
fn goal_prompt_templates_have_no_unrendered_placeholders() {
    let goal = ThreadGoal {
        thread_id: "templates".into(),
        objective: "Finish".into(),
        status: ThreadGoalStatus::Active,
        token_budget: None,
        tokens_used: 3,
        time_used_seconds: 4,
        created_at: OffsetDateTime::UNIX_EPOCH,
        updated_at: OffsetDateTime::UNIX_EPOCH,
    };
    for prompt in [
        continuation_prompt(&goal),
        goal_prompts::continuation_instructions(&goal),
        goal_prompts::budget_limit_prompt(&goal),
        goal_prompts::budget_limit_instructions(&goal),
        objective_updated_prompt(&goal),
    ] {
        assert!(!prompt.contains("{{"), "unrendered placeholder in {prompt}");
    }
    assert!(goal_prompts::continuation_instructions(&goal).contains("- Token budget: none\n"));
    assert!(continuation_prompt(&goal).contains("- Tokens remaining: unbounded\n"));
}
