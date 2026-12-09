use std::sync::Arc;

use roder_api::events::ThreadId;
use roder_api::inference::ToolCallCompleted;
use roder_api::teams::AgentTeamDisplayMode;
use roder_api::tools::ToolResult;
use serde_json::{Value, json};

use crate::runtime::Runtime;
use crate::teams::TeamStartRequest;
use crate::teams::message_board::BoardAction;

use super::{control_error, control_ok};

pub(super) const AGENT_MESSAGE_BOARD: &str = "agent_message_board";

pub(super) fn parameters() -> Value {
    json!({
        "type": "object",
        "required": ["action"],
        "additionalProperties": false,
        "properties": {
            "action": {
                "type": "string",
                "enum": ["list_channels", "create_channel", "subscribe", "unsubscribe",
                    "post", "list_posts", "read_post", "claim", "release", "handoff", "complete"]
            },
            "channel": {
                "type": "string",
                "description": "Required for create_channel, subscribe and unsubscribe. post defaults to general; list_posts filters by it."
            },
            "description": { "type": "string", "description": "create_channel description." },
            "text": { "type": "string", "description": "Required for post; up to 8192 bytes." },
            "claimable": { "type": "boolean", "description": "Post as a work item agents can claim." },
            "reply_to": { "type": "string", "description": "Post ID to reply to in the same channel." },
            "notify": {
                "type": "array", "items": { "type": "string" }, "maxItems": 32,
                "description": "Agent targets notified of a post, besides channel subscribers."
            },
            "post_id": { "type": "string", "description": "For read_post, claim, release, handoff and complete." },
            "target": { "type": "string", "description": "handoff recipient; receives your claim and a notice." },
            "evidence": { "type": "string", "description": "Required for complete: outcome and verification." },
            "query": { "type": "string", "description": "Case-insensitive list_posts filter." },
            "before": { "type": "string", "description": "next_before cursor from list_posts." },
            "limit": { "type": "integer", "minimum": 1, "maximum": 25, "default": 10 }
        }
    })
}

impl Runtime {
    pub(super) async fn message_board_tool(
        self: &Arc<Self>,
        caller: &ThreadId,
        call: &ToolCallCompleted,
        arguments: Value,
    ) -> ToolResult {
        let action = match serde_json::from_value::<BoardAction>(arguments) {
            Ok(action) => action,
            Err(err) => return control_error(call, "invalid_arguments", err),
        };
        // Once accepted, finish the team snapshot commit even if the calling turn
        // is interrupted while the filesystem is completing the rename.
        let runtime = Arc::clone(self);
        let caller = caller.clone();
        match tokio::spawn(async move { runtime.apply_message_board_action(&caller, action).await })
            .await
        {
            Ok(Ok(value)) => control_ok(call, value.to_string(), value),
            Ok(Err(err)) => control_error(call, "message_board_error", err),
            Err(err) => control_error(call, "message_board_error", err),
        }
    }

    async fn apply_message_board_action(
        self: &Arc<Self>,
        caller: &ThreadId,
        mut action: BoardAction,
    ) -> anyhow::Result<Value> {
        if action.is_read_only() {
            self.ensure_execution_authority()?;
            // Scan an owned team snapshot without holding the team's mutation lock.
            let teams = self.caller_agents(caller).await;
            return action.read(teams.first(), caller);
        }
        // Serialize lazy root-team creation with spawn_agent, so the first post and children
        // always land in the same team.
        let _guard = self.agent_team_spawn_lock.lock().await;
        self.ensure_execution_authority()?;
        let team = match self.caller_agents(caller).await.into_iter().next() {
            Some(team) => team,
            None => {
                self.start_team(TeamStartRequest {
                    lead_thread_id: Some(caller.clone()),
                    display_mode: AgentTeamDisplayMode::InProcess,
                    members: Vec::new(),
                })
                .await?
            }
        };
        let actor = team
            .members
            .iter()
            .find(|member| member.thread_id == *caller)
            .ok_or_else(|| anyhow::anyhow!("caller is not a member of this team"))?;
        let resolve = |target: &mut String| -> anyhow::Result<()> {
            *target =
                Self::resolve_agent_target_in_teams(caller, target, std::slice::from_ref(&team))?
                    .member
                    .id;
            Ok(())
        };
        match &mut action {
            BoardAction::Post { notify, .. } => {
                anyhow::ensure!(
                    notify.len() <= 32,
                    "notify accepts at most 32 agent targets"
                );
                for target in notify {
                    resolve(target)?;
                }
            }
            BoardAction::Handoff { target, .. } => resolve(target)?,
            _ => {}
        }
        let result = self
            .teams
            .apply_board_action(&team.id, &actor.id, action)
            .await?;
        for recipient in team
            .members
            .iter()
            .filter(|member| result.recipients.contains(&member.id))
        {
            let _ = self
                .try_deliver_team_mailbox_to_active_turn(&team.id, recipient)
                .await;
        }
        Ok(result.value)
    }
}
