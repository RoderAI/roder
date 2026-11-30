use std::sync::Arc;

use anyhow::Context;
use futures::StreamExt;
use roder_api::inference::{
    AgentInferenceRequest, HostedWebSearchConfig, InferenceEngine, InferenceEvent,
    InferenceTurnContext, InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig,
    RuntimeHints, RuntimeProfile,
};
use roder_api::media::data_url;
use roder_api::tools::ToolChoice;
use roder_api::transcript::{InputImage, TranscriptItem, UserMessage};
use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, invalid_params};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("webwright/prepare", |s, p| {
            Box::pin(s.handle_webwright_prepare(p))
        })
        .typed("webwright/artifacts", |s, p| {
            Box::pin(s.handle_webwright_artifacts(p))
        })
        .typed("webwright/latestRun", |s, p| {
            Box::pin(s.handle_webwright_latest_run(p))
        })
        .typed("webwright/report", |s, p| {
            Box::pin(s.handle_webwright_report(p))
        })
        .typed("webwright/verify", |s, p| {
            Box::pin(s.handle_webwright_verify(p))
        })
        .typed("webwright/visualJudge", |s, p| {
            Box::pin(s.handle_webwright_visual_judge(p))
        })
        .typed("webwright/export", |s, p| {
            Box::pin(s.handle_webwright_export(p))
        })
        .typed("webwright/setup", |s, p| {
            Box::pin(s.handle_webwright_setup(p))
        })
        .typed("webwright/submit", |s, p| {
            Box::pin(s.handle_webwright_submit(p))
        })
        .typed("webwright/rerun", |s, p| {
            Box::pin(s.handle_webwright_rerun(p))
        });
}

impl AppServer {
    #[cfg(feature = "webwright")]
    async fn handle_webwright_prepare(
        &self,
        params: WebwrightPrepareParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .webwright_workspace_root(params.workspace.clone())
            .await?;
        let result = crate::webwright::prepare(&root, params).map_err(invalid_params)?;
        Ok(serde_json::to_value(result).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn handle_webwright_artifacts(
        &self,
        params: WebwrightWorkspaceParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .webwright_workspace_root(params.workspace_root.clone())
            .await?;
        let result = crate::webwright::artifacts(&root, params).map_err(invalid_params)?;
        Ok(serde_json::to_value(result).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn handle_webwright_latest_run(
        &self,
        params: WebwrightWorkspaceParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .webwright_workspace_root(params.workspace_root.clone())
            .await?;
        let result = crate::webwright::latest_run(&root, params).map_err(invalid_params)?;
        Ok(serde_json::to_value(result).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn handle_webwright_report(
        &self,
        params: WebwrightWorkspaceParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .webwright_workspace_root(params.workspace_root.clone())
            .await?;
        let result = crate::webwright::report(&root, params).map_err(invalid_params)?;
        Ok(serde_json::to_value(result).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn handle_webwright_verify(
        &self,
        params: WebwrightWorkspaceParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .webwright_workspace_root(params.workspace_root.clone())
            .await?;
        let result = crate::webwright::verify(&root, params).map_err(invalid_params)?;
        Ok(serde_json::to_value(result).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn handle_webwright_visual_judge(
        &self,
        params: WebwrightVisualJudgeParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .webwright_workspace_root(params.workspace_root.clone())
            .await?;
        let cfg = self.runtime.status().await;
        let provider = cfg.default_provider;
        let model = cfg.default_model;
        let engine = self.runtime.registry().inference_engine(&provider);
        let provider_image_input = engine
            .as_ref()
            .map(|engine| engine.capabilities().image_input)
            .unwrap_or(false);
        let step = crate::webwright::visual_judge_step(
            &root,
            params,
            provider.clone(),
            model.clone(),
            provider_image_input,
        )
        .map_err(invalid_params)?;
        let result = match step {
            crate::webwright::WebwrightVisualJudgeStep::Done(result) => result,
            crate::webwright::WebwrightVisualJudgeStep::Ready {
                workspace,
                prepared,
                provider,
                model,
            } => match engine {
                Some(engine) => match self
                    .run_webwright_visual_judge(engine, &provider, &model, &prepared)
                    .await
                {
                    Ok(response) => crate::webwright::complete_visual_judge(
                        &prepared, provider, model, response,
                    )
                    .map_err(internal_error)?,
                    Err(err) => crate::webwright::fail_visual_judge(
                        &workspace,
                        Some(&prepared),
                        provider,
                        model,
                        err.to_string(),
                    )
                    .map_err(internal_error)?,
                },
                None => crate::webwright::fail_visual_judge(
                    &workspace,
                    Some(&prepared),
                    provider,
                    model,
                    "active provider is not registered".to_string(),
                )
                .map_err(internal_error)?,
            },
        };
        Ok(serde_json::to_value(result).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn handle_webwright_export(
        &self,
        params: WebwrightExportParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .webwright_workspace_root(params.workspace_root.clone())
            .await?;
        let result = crate::webwright::export(&root, params).map_err(invalid_params)?;
        Ok(serde_json::to_value(result).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn handle_webwright_setup(
        &self,
        params: WebwrightSetupParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let result = crate::webwright::setup(params).map_err(invalid_params)?;
        Ok(serde_json::to_value(result).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn handle_webwright_submit(
        &self,
        params: WebwrightSubmitParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let input = crate::webwright::submit_input(params.clone()).map_err(invalid_params)?;
        let task = self
            .submit_task(TasksSubmitParams {
                executor_id: crate::webwright::task_executor_id(),
                input,
                thread_id: params.thread_id,
                turn_id: params.turn_id,
                workspace: params.workspace,
            })
            .await?;
        Ok(serde_json::to_value(WebwrightSubmitResult { task }).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn handle_webwright_rerun(
        &self,
        params: WebwrightRerunParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .webwright_workspace_root(params.workspace_root.clone())
            .await?;
        let thread_id = params.thread_id.clone();
        let turn_id = params.turn_id.clone();
        let plan = crate::webwright::prepare_rerun(&root, params).map_err(invalid_params)?;
        let task = self
            .submit_task(TasksSubmitParams {
                executor_id: crate::webwright::process_executor_id(),
                input: plan.task_input.clone(),
                thread_id,
                turn_id,
                workspace: Some(root.display().to_string()),
            })
            .await?;
        Ok(serde_json::to_value(crate::webwright::rerun_result(task, plan)).unwrap())
    }

    #[cfg(feature = "webwright")]
    async fn webwright_workspace_root(
        &self,
        requested: Option<String>,
    ) -> Result<std::path::PathBuf, JsonRpcError> {
        let runtime_workspace = self.runtime.status().await.workspace;
        crate::webwright::workspace_root(runtime_workspace, requested).map_err(invalid_params)
    }

    #[cfg(feature = "webwright")]
    async fn run_webwright_visual_judge(
        &self,
        engine: Arc<dyn InferenceEngine>,
        provider: &str,
        model: &str,
        prepared: &roder_ext_webwright::WebwrightPreparedVisualJudge,
    ) -> anyhow::Result<String> {
        let image_url = screenshot_data_url(&prepared.screenshot_path)?;
        let request = AgentInferenceRequest {
            model: ModelSelection::roder(provider, model),
            instructions: InstructionBundle::default(),
            transcript: vec![TranscriptItem::UserMessage(UserMessage::with_images(
                prepared.prompt.clone(),
                vec![InputImage { image_url }],
            ))],
            tools: Vec::new(),
            tool_choice: ToolChoice::None,
            reasoning: ReasoningConfig::default(),
            output: OutputConfig {
                max_tokens: Some(600),
                temperature: Some(0.0),
                top_p: None,
                response_format: None,
            },
            runtime: RuntimeHints {
                profile: RuntimeProfile::Eval,
                hosted_web_search: HostedWebSearchConfig::disabled(),
                ..RuntimeHints::default()
            },
            metadata: serde_json::json!({
                "feature": "webwright_visual_judge",
                "workspaceStored": true
            }),
        };
        let thread_id = format!("webwright-visual-{}", uuid::Uuid::new_v4());
        let turn_id = "visual-judge";
        let mut stream = engine
            .stream_turn(
                InferenceTurnContext {
                    thread_id: &thread_id,
                    turn_id,
                    tool_executor: None,
                },
                request,
            )
            .await?;
        let mut response = String::new();
        while let Some(event) = stream.next().await {
            match event? {
                InferenceEvent::MessageDelta(delta) => response.push_str(&delta.text),
                InferenceEvent::Failed(failure) => anyhow::bail!(failure.message),
                InferenceEvent::Completed(_) => break,
                _ => {}
            }
        }
        Ok(response)
    }
}

#[cfg(feature = "webwright")]
fn screenshot_data_url(path: &std::path::Path) -> anyhow::Result<String> {
    let bytes = std::fs::read(path)
        .map_err(anyhow::Error::from)
        .with_context(|| format!("read screenshot {}", path.display()))?;
    let bytes_base64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    Ok(data_url("image/png", &bytes_base64))
}
