use roder_api::events::RoderEvent;
use roder_api::workflow::{
    WorkflowImportDecision, WorkflowImportDecisionKind, WorkflowImportItem, WorkflowImportScan,
    WorkflowImportState,
};
use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, not_found};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("workflow/scan", |s, p| Box::pin(s.handle_workflow_scan(p)))
        .typed("workflow/preview", |s, p| {
            Box::pin(s.handle_workflow_preview(p))
        })
        .typed("workflow/enable", |s, p| {
            Box::pin(s.handle_workflow_enable(p))
        })
        .typed("workflow/ignore", |s, p| {
            Box::pin(s.handle_workflow_ignore(p))
        })
        .typed("workflow/refresh", |s, p| {
            Box::pin(s.handle_workflow_refresh(p))
        })
        .typed("workflow/remove", |s, p| {
            Box::pin(s.handle_workflow_remove(p))
        })
        .typed("workflows/plan", |s, p| {
            Box::pin(s.handle_workflows_plan(p))
        })
        .typed("workflows/approve", |s, p| {
            Box::pin(s.handle_workflows_approve(p))
        })
        .typed("workflows/list", |s, p| {
            Box::pin(s.handle_workflows_list(p))
        })
        .typed("workflows/get", |s, p| Box::pin(s.handle_workflows_get(p)))
        .typed("workflows/pause", |s, p| {
            Box::pin(s.handle_workflows_pause(p))
        })
        .typed("workflows/resume", |s, p| {
            Box::pin(s.handle_workflows_resume(p))
        })
        .typed("workflows/stop", |s, p| {
            Box::pin(s.handle_workflows_stop(p))
        })
        .typed("workflows/restartAgent", |s, p| {
            Box::pin(s.handle_workflows_restart_agent(p))
        })
        .typed("workflows/save", |s, p| {
            Box::pin(s.handle_workflows_save(p))
        })
        .typed("workflows/scripts/list", |s, p| {
            Box::pin(s.handle_workflows_scripts_list(p))
        })
        .typed("workflows/scripts/read", |s, p| {
            Box::pin(s.handle_workflows_scripts_read(p))
        })
        .typed("workflows/scripts/delete", |s, p| {
            Box::pin(s.handle_workflows_scripts_delete(p))
        });
}

impl AppServer {
    async fn handle_workflow_scan(
        &self,
        params: WorkflowScanParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let scan = self
            .workflow_scan(params.workspace, params.include_user)
            .await?;
        self.runtime
            .emit(RoderEvent::WorkflowImportsDetected(
                roder_api::events::WorkflowImportsDetected {
                    workspace: scan.workspace.clone(),
                    items: scan.items.clone(),
                    errors: scan.errors.clone(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        Ok(serde_json::to_value(WorkflowScanResult { scan }).unwrap())
    }

    async fn handle_workflow_preview(
        &self,
        params: WorkflowPreviewParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let mut items = self.workflow_scan(params.workspace, true).await?.items;
        if let Some(item_id) = params.item_id {
            items.retain(|item| item.id == item_id);
        }
        for item in &mut items {
            item.state = WorkflowImportState::Previewed;
            self.runtime
                .emit(RoderEvent::WorkflowImportPreviewed(
                    roder_api::events::WorkflowImportPreviewed {
                        item: item.clone(),
                        timestamp: time::OffsetDateTime::now_utc(),
                    },
                ))
                .await;
        }
        Ok(serde_json::to_value(WorkflowPreviewResult { items }).unwrap())
    }

    async fn handle_workflow_enable(
        &self,
        params: WorkflowEnableParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let mut item = self
            .find_workflow_item(params.workspace, &params.item_id)
            .await?;
        if item.approval_required && !params.approve_side_effects {
            return Err(JsonRpcError {
                code: -32040,
                message: format!("workflow import {:?} requires approval", item.id),
                data: Some(serde_json::json!({
                    "itemId": item.id,
                    "source": item.source,
                    "risk": item.risk,
                })),
            });
        }
        item.state = WorkflowImportState::Enabled;
        item.enabled_at = Some(time::OffsetDateTime::now_utc());
        let decision = self
            .record_workflow_decision(
                &item,
                WorkflowImportDecisionKind::Enable,
                params.approve_side_effects,
            )
            .await?;
        self.runtime
            .emit(RoderEvent::WorkflowImportEnabled(
                roder_api::events::WorkflowImportEnabled {
                    item: item.clone(),
                    decision: decision.clone(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        Ok(serde_json::to_value(WorkflowEnableResult { item, decision }).unwrap())
    }

    async fn handle_workflow_ignore(
        &self,
        params: WorkflowIgnoreParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let item = self
            .find_workflow_item(params.workspace, &params.item_id)
            .await?;
        let decision = self
            .record_workflow_decision(&item, WorkflowImportDecisionKind::Ignore, false)
            .await?;
        Ok(serde_json::to_value(WorkflowIgnoreResult {
            item_id: item.id,
            decision,
        })
        .unwrap())
    }

    async fn handle_workflow_refresh(
        &self,
        params: WorkflowRefreshParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let mut scan = self.workflow_scan(params.workspace, true).await?;
        let decisions = load_workflow_decisions().map_err(internal_error)?;
        let mut stale = Vec::new();
        for item in &mut scan.items {
            if let Some(decision) = decisions.iter().find(|decision| {
                decision.item_id == item.id
                    && matches!(decision.decision, WorkflowImportDecisionKind::Enable)
            }) && decision.source_hash != item.source.hash
            {
                item.state = WorkflowImportState::Stale;
                stale.push(item.clone());
                self.runtime
                    .emit(RoderEvent::WorkflowImportStale(
                        roder_api::events::WorkflowImportStale {
                            item: item.clone(),
                            previous_hash: decision.source_hash.clone(),
                            timestamp: time::OffsetDateTime::now_utc(),
                        },
                    ))
                    .await;
            }
        }
        Ok(serde_json::to_value(WorkflowRefreshResult { scan, stale }).unwrap())
    }

    async fn handle_workflow_remove(
        &self,
        params: WorkflowRemoveParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let item = self
            .find_workflow_item(params.workspace, &params.item_id)
            .await?;
        let decision = self
            .record_workflow_decision(&item, WorkflowImportDecisionKind::Remove, false)
            .await?;
        self.runtime
            .emit(RoderEvent::WorkflowImportDisabled(
                roder_api::events::WorkflowImportDisabled {
                    item_id: item.id.clone(),
                    decision: decision.clone(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        Ok(serde_json::to_value(WorkflowRemoveResult {
            item_id: item.id,
            state: WorkflowImportState::Removed,
            decision,
        })
        .unwrap())
    }

    async fn handle_workflows_plan(
        &self,
        params: WorkflowsPlanParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .plan(params)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_approve(
        &self,
        params: WorkflowsApproveParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .approve(params)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_list(
        &self,
        params: WorkflowsListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .list(params)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_get(
        &self,
        params: WorkflowsGetParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .get(params)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_pause(
        &self,
        params: WorkflowsPauseParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .pause(params)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_resume(
        &self,
        params: WorkflowsResumeParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .resume(params)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_stop(
        &self,
        params: WorkflowsStopParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .stop(params)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_restart_agent(
        &self,
        params: WorkflowsRestartAgentParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .restart_agent(params)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_save(
        &self,
        params: WorkflowsSaveParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .save(params)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_scripts_list(
        &self,
        params: WorkflowsScriptsListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .scripts_list(params)
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_scripts_read(
        &self,
        params: WorkflowsScriptsReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .scripts_read(params)
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn handle_workflows_scripts_delete(
        &self,
        params: WorkflowsScriptsDeleteParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.workflows
            .scripts_delete(params)
            .map(|result| serde_json::to_value(result).unwrap())
            .map_err(internal_error)
    }

    async fn workflow_scan(
        &self,
        workspace: Option<String>,
        include_user: bool,
    ) -> Result<WorkflowImportScan, JsonRpcError> {
        let workspace = match workspace {
            Some(workspace) => std::path::PathBuf::from(workspace),
            None => self
                .runtime
                .status()
                .await
                .workspace
                .map(std::path::PathBuf::from)
                .or_else(|| std::env::current_dir().ok())
                .ok_or_else(|| JsonRpcError {
                    code: -32000,
                    message: "could not resolve workflow import workspace".to_string(),
                    data: None,
                })?,
        };
        let mut options = roder_config::WorkflowScanOptions::new(workspace);
        options.include_user = include_user;
        if include_user {
            options.user_roots.push(roder_config::config_dir());
            if let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) {
                options.user_roots.push(home.join(".agents"));
            }
        }
        Ok(roder_config::scan_workflow_imports(options))
    }

    async fn find_workflow_item(
        &self,
        workspace: Option<String>,
        item_id: &str,
    ) -> Result<WorkflowImportItem, JsonRpcError> {
        self.workflow_scan(workspace, true)
            .await?
            .items
            .into_iter()
            .find(|item| item.id == item_id)
            .ok_or_else(|| not_found(format!("unknown workflow import {item_id:?}")))
    }

    async fn record_workflow_decision(
        &self,
        item: &WorkflowImportItem,
        decision: WorkflowImportDecisionKind,
        approved_side_effects: bool,
    ) -> Result<WorkflowImportDecision, JsonRpcError> {
        let decision = WorkflowImportDecision {
            item_id: item.id.clone(),
            decision,
            source_hash: item.source.hash.clone(),
            approved_side_effects,
            decided_at: time::OffsetDateTime::now_utc(),
        };
        let mut decisions = load_workflow_decisions().map_err(internal_error)?;
        decisions.retain(|existing| existing.item_id != decision.item_id);
        decisions.push(decision.clone());
        save_workflow_decisions(&decisions).map_err(internal_error)?;
        Ok(decision)
    }
}

fn workflow_decisions_path() -> anyhow::Result<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("RODER_WORKFLOW_IMPORTS_PATH") {
        return Ok(std::path::PathBuf::from(path));
    }
    Ok(roder_config::config_dir().join("workflow-imports.json"))
}

fn load_workflow_decisions() -> anyhow::Result<Vec<WorkflowImportDecision>> {
    let path = workflow_decisions_path()?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&text)?)
}

fn save_workflow_decisions(decisions: &[WorkflowImportDecision]) -> anyhow::Result<()> {
    let path = workflow_decisions_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(decisions)?;
    std::fs::write(path, text)?;
    Ok(())
}
