use roder_core::{
    TeamMemberStartRequest as RuntimeTeamMemberStartRequest,
    TeamStartRequest as RuntimeTeamStartRequest, TeamState,
};
use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, invalid_params};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("team/start", |s, p| Box::pin(s.handle_team_start(p)))
        .typed("team/list", |s, p| Box::pin(s.handle_team_list(p)))
        .typed("team/read", |s, p| Box::pin(s.handle_team_read(p)))
        .typed("team/member/start", |s, p| {
            Box::pin(s.handle_team_member_start(p))
        })
        .typed("team/member/message", |s, p| {
            Box::pin(s.handle_team_member_message(p))
        })
        .typed("team/member/interrupt", |s, p| {
            Box::pin(s.handle_team_member_interrupt(p))
        })
        .typed("team/member/focus", |s, p| {
            Box::pin(s.handle_team_member_focus(p))
        })
        .typed("team/cleanup", |s, p| Box::pin(s.handle_team_cleanup(p)))
        .no_params("team/pane/focus", |_| {
            Box::pin(async { Err(split_pane_unsupported_error("team/pane/focus")) })
        })
        .no_params("team/pane/cleanup", |_| {
            Box::pin(async { Err(split_pane_unsupported_error("team/pane/cleanup")) })
        });
}

impl AppServer {
    async fn handle_team_start(
        &self,
        params: TeamStartParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let team = self
            .runtime
            .start_team(RuntimeTeamStartRequest {
                lead_thread_id: params.lead_thread_id,
                display_mode: params.display_mode.unwrap_or_default(),
                members: params
                    .members
                    .into_iter()
                    .map(|member| RuntimeTeamMemberStartRequest {
                        name: member.name,
                        model_provider: member.model_provider,
                        model: member.model,
                    })
                    .collect(),
            })
            .await
            .map_err(internal_error)?;
        let descriptor = team_descriptor(team);
        Ok(serde_json::to_value(TeamStartResult { team: descriptor }).unwrap())
    }

    async fn handle_team_list(
        &self,
        params: TeamListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let mut teams = self
            .runtime
            .list_teams()
            .await
            .into_iter()
            .map(team_descriptor)
            .collect::<Vec<_>>();
        if let Some(limit) = params.limit {
            teams.truncate(limit);
        }
        Ok(serde_json::to_value(TeamListResult {
            data: teams,
            next_cursor: None,
        })
        .unwrap())
    }

    async fn handle_team_read(
        &self,
        params: TeamReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let Some(team) = self.runtime.read_team(&params.team_id).await else {
            return Ok(serde_json::to_value(TeamReadResult {
                team: None,
                messages: Vec::new(),
            })
            .unwrap());
        };
        let messages = team.mailbox.clone();
        Ok(serde_json::to_value(TeamReadResult {
            team: Some(team_descriptor(team)),
            messages,
        })
        .unwrap())
    }

    async fn handle_team_member_start(
        &self,
        params: TeamMemberStartParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let team = self
            .runtime
            .start_team_member(
                &params.team_id,
                RuntimeTeamMemberStartRequest {
                    name: params.name,
                    model_provider: params.model_provider,
                    model: params.model,
                },
            )
            .await
            .map_err(internal_error)?;
        let member = team
            .members
            .last()
            .cloned()
            .ok_or_else(|| internal_error("team member was not added"))?;
        Ok(serde_json::to_value(TeamMemberStartResult { member }).unwrap())
    }

    async fn handle_team_member_message(
        &self,
        params: TeamMemberMessageParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let turn_id = self
            .runtime
            .message_team_member(&params.team_id, &params.member_id, params.text)
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(TeamMemberMessageResult { turn_id }).unwrap())
    }

    async fn handle_team_member_interrupt(
        &self,
        params: TeamMemberInterruptParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let turn_id = self
            .runtime
            .interrupt_team_member(&params.team_id, &params.member_id)
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(TeamMemberInterruptResult {
            interrupted: turn_id.is_some(),
            turn_id,
        })
        .unwrap())
    }

    async fn handle_team_member_focus(
        &self,
        params: TeamMemberFocusParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let team = self
            .runtime
            .read_team(&params.team_id)
            .await
            .ok_or_else(|| invalid_params(format!("unknown team {:?}", params.team_id)))?;
        if !team
            .members
            .iter()
            .any(|member| member.id == params.member_id)
        {
            return Err(invalid_params(format!(
                "unknown team member {:?}",
                params.member_id
            )));
        }
        Ok(serde_json::to_value(TeamMemberFocusResult {
            focused_member_id: params.member_id,
        })
        .unwrap())
    }

    async fn handle_team_cleanup(
        &self,
        params: TeamCleanupParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let cleaned = self
            .runtime
            .cleanup_team(&params.team_id, params.force)
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(TeamCleanupResult { cleaned }).unwrap())
    }
}

fn team_descriptor(team: TeamState) -> TeamDescriptor {
    TeamDescriptor {
        id: team.id,
        lead_thread_id: team.lead_thread_id,
        display_mode: team.display_mode,
        members: team.members,
        tasks: team.tasks,
    }
}

fn split_pane_unsupported_error(method: &str) -> JsonRpcError {
    JsonRpcError {
        code: -32601,
        message: format!(
            "{method} is only available inside a split-pane TUI backend; headless app-server clients should use team/member/focus"
        ),
        data: Some(serde_json::json!({
            "supportedAlternative": "team/member/focus"
        })),
    }
}
