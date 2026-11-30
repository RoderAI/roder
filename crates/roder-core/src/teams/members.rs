use std::path::PathBuf;

use roder_api::events::ThreadId;
use roder_api::policy_mode::PolicyMode;
use roder_api::teams::{TeamMemberDescriptor, TeamMemberId, TeamMemberRole, TeamMemberStatus};

pub(crate) fn lead_member(
    thread_id: ThreadId,
    model_provider: Option<String>,
    model: Option<String>,
    policy_mode: PolicyMode,
) -> TeamMemberDescriptor {
    TeamMemberDescriptor {
        id: "lead".to_string(),
        role: TeamMemberRole::Lead,
        name: "Lead".to_string(),
        task_name: Some("root".to_string()),
        agent_path: Some("/root".to_string()),
        thread_id,
        parent_thread_id: None,
        current_turn_id: None,
        model_provider,
        model,
        policy_mode,
        status: TeamMemberStatus::Idle,
        final_message: None,
        terminal_error: None,
        pane_id: None,
    }
}

pub(crate) fn teammate_member(
    id: TeamMemberId,
    name: String,
    thread_id: ThreadId,
    model_provider: Option<String>,
    model: Option<String>,
    policy_mode: PolicyMode,
) -> TeamMemberDescriptor {
    TeamMemberDescriptor {
        id,
        role: TeamMemberRole::Teammate,
        name,
        task_name: None,
        agent_path: None,
        thread_id,
        parent_thread_id: None,
        current_turn_id: None,
        model_provider,
        model,
        policy_mode,
        status: TeamMemberStatus::Idle,
        final_message: None,
        terminal_error: None,
        pane_id: None,
    }
}

pub(crate) fn default_team_data_dir() -> PathBuf {
    std::env::var_os("RODER_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".roder")))
        .unwrap_or_else(|| PathBuf::from(".roder"))
        .join("teams")
}
