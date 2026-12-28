use super::*;

pub(in crate::app) fn pending_turn_input(
    text: String,
    images: Vec<InputImage>,
) -> Vec<TurnInputItem> {
    let mut input = Vec::new();
    if !text.is_empty() {
        input.push(TurnInputItem {
            kind: "text".to_string(),
            text: Some(text),
            path: None,
            image_url: None,
        });
    }
    input.extend(images.into_iter().map(|image| TurnInputItem {
        kind: "image".to_string(),
        text: None,
        path: None,
        image_url: Some(image.image_url),
    }));
    input
}

pub(in crate::app) fn decode_response<T: serde::de::DeserializeOwned>(
    res: JsonRpcResponse,
) -> anyhow::Result<T> {
    if let Some(error) = res.error {
        anyhow::bail!("{} ({})", error.message, error.code);
    }
    let Some(result) = res.result else {
        anyhow::bail!("missing result");
    };
    Ok(serde_json::from_value(result)?)
}

pub(super) async fn thread_request<T: serde::de::DeserializeOwned>(
    client: &impl AppClient,
    method: &str,
    params: impl serde::Serialize,
) -> anyhow::Result<T> {
    let response = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(serde_json::json!(method)),
            method: method.into(),
            params: Some(serde_json::to_value(params)?),
        })
        .await;
    decode_response(response)
}

pub(in crate::app) async fn create_single_root_workspace<C>(
    client: &C,
    cwd: &str,
) -> anyhow::Result<(String, String)>
where
    C: AppClient,
{
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("workspace/create")),
            method: "workspace/create".to_string(),
            params: Some(
                serde_json::to_value(WorkspaceCreateParams {
                    name: None,
                    roots: vec![WorkspaceRootInput {
                        path: cwd.to_string(),
                        name: None,
                    }],
                    default_root_path: Some(cwd.to_string()),
                })
                .unwrap(),
            ),
        })
        .await;
    let result: WorkspaceCreateResult = decode_response(res)?;
    let root_id = result.workspace.default_root_id.clone();
    Ok((result.workspace.id, root_id))
}

pub(in crate::app) async fn thread_state<C>(
    client: &C,
    thread_id: &str,
) -> anyhow::Result<ThreadStateResult>
where
    C: AppClient,
{
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/state")),
            method: "thread/state".to_string(),
            params: Some(serde_json::json!({"threadId":thread_id})),
        })
        .await;
    decode_response(res)
}

pub(in crate::app) async fn team_read<C>(
    client: &C,
    team_id: &str,
) -> anyhow::Result<TeamReadResult>
where
    C: AppClient,
{
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("team/read")),
            method: "team/read".to_string(),
            params: Some(
                serde_json::to_value(TeamReadParams {
                    team_id: team_id.to_string(),
                })
                .unwrap(),
            ),
        })
        .await;
    decode_response(res)
}

pub(in crate::app) async fn settings_get<C>(client: &C) -> anyhow::Result<SettingsGetResult>
where
    C: AppClient,
{
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("settings/get")),
            method: "settings/get".to_string(),
            params: None,
        })
        .await;
    decode_response(res)
}

pub(in crate::app) fn default_shell_settings() -> ShellSettings {
    let shell = roder_api::command_shell::default_command_shell();
    ShellSettings {
        options: roder_api::command_shell::command_shell_options(&shell),
        shell,
    }
}

pub(in crate::app) async fn request_provider_list(
    client: &impl AppClient,
) -> anyhow::Result<ProvidersListResult> {
    let response = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(serde_json::json!("providers/list")),
            method: "providers/list".into(),
            params: None,
        })
        .await;
    decode_response(response)
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) async fn providers_list(&self) -> anyhow::Result<ProvidersListResult> {
        request_provider_list(&self.client).await
    }

    pub(in crate::app) async fn refresh_providers_list(&mut self) -> anyhow::Result<()> {
        // Drop a list requested before whatever prompted this refresh.
        self.invalidate_model_catalog();
        let list = self.providers_list().await?;
        self.apply_provider_list_defaults(&list);
        self.apply_provider_list(&list);
        Ok(())
    }

    /// Update what the menus offer. The thread keeps the model it uses.
    pub(in crate::app) fn apply_provider_list(&mut self, list: &ProvidersListResult) {
        self.provider_choices = provider_choices_from_list(list);
        self.model_options = provider_options_from_list(list);
        self.model_context_window =
            context_window_from_options(&self.model_options, &self.provider, &self.model)
                .or_else(|| context_window_for_provider_model(&self.provider, &self.model));
    }

    pub(in crate::app) async fn speech_providers_list(
        &self,
    ) -> anyhow::Result<SpeechProvidersListResult> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("speech/providers/list")),
                method: "speech/providers/list".to_string(),
                params: None,
            })
            .await;
        decode_response(res)
    }

    pub(in crate::app) async fn agents_list(&self) -> anyhow::Result<AgentsListResult> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("agents/list")),
                method: "agents/list".to_string(),
                params: None,
            })
            .await;
        decode_response(res)
    }

    pub(in crate::app) async fn tasks_list(&self) -> anyhow::Result<TasksListResult> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("tasks/list")),
                method: "tasks/list".to_string(),
                params: None,
            })
            .await;
        decode_response(res)
    }

    pub(in crate::app) async fn runners_list(&self) -> anyhow::Result<RunnersListResult> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("runners/list")),
                method: "runners/list".to_string(),
                params: None,
            })
            .await;
        decode_response(res)
    }

    pub(in crate::app) async fn task_get(&self, task_id: &str) -> anyhow::Result<TasksGetResult> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("tasks/get")),
                method: "tasks/get".to_string(),
                params: Some(serde_json::to_value(TasksGetParams {
                    task_id: task_id.to_string(),
                })?),
            })
            .await;
        decode_response(res)
    }
}
