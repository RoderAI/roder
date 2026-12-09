use roder_api::goals::ThreadGoal;
use roder_api::policy_mode::PolicyMode;

pub(super) fn permission_prompt(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Bypass => include_str!("full_access.md"),
        PolicyMode::Plan => {
            "Goal permissions: Plan mode. Inspect and plan within the current permissions; file modifications remain denied. A goal does not grant permission to leave Plan mode."
        }
        PolicyMode::AcceptAll => {
            "Goal permissions: Accept All mode. Continue authorized work using the configured auto-approved tools. Other tools may require approval. A goal does not expand these permissions."
        }
        PolicyMode::Default => {
            "Goal permissions: Default mode. Continue authorized work; side-effecting tools use the normal approval flow. A goal does not grant Full Access or expand these permissions."
        }
    }
}

/// Where a rendered goal prompt is delivered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenderMode {
    /// Developer instructions are re-sent on every inference round inside the
    /// provider's cached prompt prefix, so they carry only facts that stay fixed
    /// while the goal runs. Live usage is available through `get_goal`.
    Developer,
    /// Messages are appended to the conversation once and persisted, so they
    /// snapshot live usage without invalidating earlier cached history.
    Message,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BudgetFacts {
    Continuation,
    BudgetLimit,
}

fn budget_section(goal: &ThreadGoal, facts: BudgetFacts, mode: RenderMode) -> String {
    let token_budget = goal
        .token_budget
        .map_or_else(|| "none".to_string(), |budget| budget.to_string());
    let lines = match (mode, facts) {
        (RenderMode::Developer, _) => vec![
            format!("Token budget: {token_budget}"),
            "Live usage: call get_goal for tokens used, tokens remaining, and elapsed time."
                .to_string(),
        ],
        (RenderMode::Message, BudgetFacts::Continuation) => vec![
            format!("Tokens used: {}", goal.tokens_used),
            format!("Token budget: {token_budget}"),
            format!("Tokens remaining: {}", remaining_tokens(goal)),
        ],
        (RenderMode::Message, BudgetFacts::BudgetLimit) => vec![
            format!(
                "Time spent pursuing goal: {} seconds",
                goal.time_used_seconds
            ),
            format!("Tokens used: {}", goal.tokens_used),
            format!("Token budget: {token_budget}"),
        ],
    };
    let mut section = "Budget:".to_string();
    for line in lines {
        section.push_str("\n- ");
        section.push_str(&line);
    }
    section
}

fn remaining_tokens(goal: &ThreadGoal) -> String {
    goal.token_budget
        .map(|budget| budget.saturating_sub(goal.tokens_used).max(0).to_string())
        .unwrap_or_else(|| "unbounded".into())
}

// Semantics from openai/codex 87be737b664: ext/goal/templates/goals. Unlike
// Codex, the developer-instruction copy omits live usage numbers so the cached
// prompt prefix stays byte-stable for the life of a goal.
fn render(template: &str, goal: &ThreadGoal, budget: Option<String>) -> String {
    let template = match budget {
        Some(budget) => template.replace("{{ budget }}", &budget),
        None => template.to_string(),
    };
    // Replace the objective last so user text cannot introduce template substitutions.
    template
        .replace("{{ tokens_used }}", &goal.tokens_used.to_string())
        .replace(
            "{{ time_used_seconds }}",
            &goal.time_used_seconds.to_string(),
        )
        .replace(
            "{{ token_budget }}",
            &goal
                .token_budget
                .map(|b| b.to_string())
                .unwrap_or_else(|| "none".into()),
        )
        .replace("{{ remaining_tokens }}", &remaining_tokens(goal))
        .replace(
            "{{ objective }}",
            &goal
                .objective
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;"),
        )
}

fn render_continuation(goal: &ThreadGoal, mode: RenderMode) -> String {
    let budget = budget_section(goal, BudgetFacts::Continuation, mode);
    render(include_str!("continuation.md"), goal, Some(budget))
}

fn render_budget_limit(goal: &ThreadGoal, mode: RenderMode) -> String {
    let budget = budget_section(goal, BudgetFacts::BudgetLimit, mode);
    render(include_str!("budget_limit.md"), goal, Some(budget))
}

/// Continuation message for a goal turn, with a snapshot of live usage.
pub(crate) fn continuation_prompt(goal: &ThreadGoal) -> String {
    render_continuation(goal, RenderMode::Message)
}

/// Continuation developer instructions, byte-stable while usage changes.
pub(super) fn continuation_instructions(goal: &ThreadGoal) -> String {
    render_continuation(goal, RenderMode::Developer)
}

pub(super) fn objective_updated_prompt(goal: &ThreadGoal) -> String {
    render(include_str!("objective_updated.md"), goal, None)
}

/// Budget-limit steer message, with a snapshot of live usage.
pub(super) fn budget_limit_prompt(goal: &ThreadGoal) -> String {
    render_budget_limit(goal, RenderMode::Message)
}

/// Budget-limit developer instructions, without live usage numbers.
pub(super) fn budget_limit_instructions(goal: &ThreadGoal) -> String {
    render_budget_limit(goal, RenderMode::Developer)
}
