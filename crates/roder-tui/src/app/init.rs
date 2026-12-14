mod thread_parts;
use super::state::ProjectRoot;
use super::*;

impl<C: LocalClient> TuiApp<C> {
    pub async fn new(client: C, model: String) -> anyhow::Result<Self> {
        Self::new_with_startup(client, model, TuiStartup::NewThread).await
    }

    pub async fn new_with_startup(
        client: C,
        model: String,
        startup: TuiStartup,
    ) -> anyhow::Result<Self> {
        let remote_panel_server = Some(client.remote_host());
        TuiApp::new_with_startup_and_remote(client, model, startup, remote_panel_server).await
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub async fn new_with_startup_and_remote(
        client: C,
        model: String,
        startup: TuiStartup,
        remote_panel_server: Option<Arc<dyn RemoteHost>>,
    ) -> anyhow::Result<Self> {
        Self::new_in_workspace(client, model, startup, remote_panel_server, None).await
    }

    pub async fn new_in_workspace(
        client: C,
        model: String,
        startup: TuiStartup,
        remote_panel_server: Option<Arc<dyn RemoteHost>>,
        workspace: Option<&str>,
    ) -> anyhow::Result<Self> {
        let project = workspace
            .map(|cwd| ProjectRoot::Ssh(cwd.to_owned()))
            .unwrap_or_default();
        Self::start_in_project(client, model, startup, remote_panel_server, project).await
    }

    /// Attach a local Flash project without changing the process directory.
    pub async fn new_in_local_project(
        client: C,
        model: String,
        startup: TuiStartup,
        root: &Path,
    ) -> anyhow::Result<Self> {
        let path = root
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Project path must be UTF-8"))?;
        let project = ProjectRoot::Local(path.to_owned());
        Self::start_in_project(client, model, startup, None, project).await
    }

    async fn start_in_project(
        client: C,
        model: String,
        startup: TuiStartup,
        remote_panel_server: Option<Arc<dyn RemoteHost>>,
        project: ProjectRoot,
    ) -> anyhow::Result<Self> {
        // Pi emits extension UI updates during thread/start and thread/resume.
        // Keep the subscription alive until the event loop starts.
        let startup_events = client.subscribe_events();
        if let TuiStartup::TeamAttach { team_id, member_id } = startup.clone() {
            let team = team_read(&client, &team_id)
                .await?
                .team
                .ok_or_else(|| anyhow::anyhow!("team not found: {}", short_id(&team_id)))?;
            let member = team
                .members
                .iter()
                .find(|member| member.id == member_id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("team member not found: {member_id}"))?;
            let thread_read = thread_resume::read_thread(&client, &member.thread_id).await?;
            let thread = thread_read.thread;
            let lifecycle = thread_read.lifecycle;
            let before = thread_read.before;
            let thread_model = member
                .model
                .clone()
                .filter(|value| !value.trim().is_empty())
                .or_else(|| {
                    thread
                        .as_ref()
                        .map(|thread| thread.model.clone())
                        .filter(|value| !value.trim().is_empty())
                })
                .unwrap_or_else(|| model.clone());
            let provider = member
                .model_provider
                .clone()
                .or_else(|| thread.as_ref().map(|thread| thread.model_provider.clone()))
                .unwrap_or_default();
            let title = Some(format!("{} ({})", member.name, short_id(&team.id)));
            let message_count = thread
                .as_ref()
                .and_then(|thread| thread.turns.as_ref())
                .map(|turns| {
                    turns
                        .iter()
                        .flat_map(|turn| turn.items.iter())
                        .filter(|item| {
                            matches!(item, Item::UserMessage { .. } | Item::AgentMessage { .. })
                        })
                        .count()
                })
                .unwrap_or_default();
            let mut app = Self::from_thread_parts(
                client,
                remote_panel_server,
                project,
                ThreadParts {
                    thread_id: member.thread_id.clone(),
                    provider,
                    thread_model,
                    requested_model: String::new(),
                    reasoning: "medium".to_string(),
                    thread_title: title,
                    thread_message_count: message_count,
                },
            )
            .await?;
            app.startup_events = Some(startup_events);
            app.team_ui.set_team(team.id, team.members);
            app.team_ui.focus_member(&member_id);
            app.load_focused_team_timeline();
            if let Some(thread) = thread {
                app.apply_resumed_thread(thread, lifecycle, before);
            }
            return Ok(app);
        }

        if let TuiStartup::ResumeThread(thread_id) = startup.clone() {
            let thread_read = thread_resume::read_thread(&client, &thread_id).await?;
            let thread = thread_read
                .thread
                .ok_or_else(|| anyhow::anyhow!("thread not found: {}", short_id(&thread_id)))?;
            // Pi publishes extension controls during resume. Other providers
            // already supplied the historical transcript, so listen for new
            // deltas immediately, before fetching settings and commands.
            let startup_events = if thread.model_provider == "pi" {
                startup_events
            } else {
                client.subscribe_events()
            };
            let provider = thread.model_provider.clone();
            let thread_model = if thread.model.trim().is_empty() {
                model.clone()
            } else {
                thread.model.clone()
            };
            let title = thread
                .name
                .clone()
                .filter(|title| !title.trim().is_empty())
                .or_else(|| (!thread.preview.trim().is_empty()).then(|| thread.preview.clone()));
            let message_count = thread
                .turns
                .as_ref()
                .map(|turns| {
                    turns
                        .iter()
                        .flat_map(|turn| turn.items.iter())
                        .filter(|item| {
                            matches!(item, Item::UserMessage { .. } | Item::AgentMessage { .. })
                        })
                        .count()
                })
                .unwrap_or_default();
            let mut app = Self::from_thread_parts(
                client,
                remote_panel_server,
                project,
                ThreadParts {
                    thread_id: thread_id.clone(),
                    provider,
                    thread_model,
                    requested_model: String::new(),
                    reasoning: "medium".to_string(),
                    thread_title: title,
                    thread_message_count: message_count,
                },
            )
            .await?;
            app.startup_events = Some(startup_events);
            app.apply_resumed_thread(thread, thread_read.lifecycle, thread_read.before);
            return Ok(app);
        }

        let cwd = match project.cwd() {
            Some(path) => path.to_owned(),
            None => std::env::current_dir()?.display().to_string(),
        };
        let (workspace_id, root_id) = create_single_root_workspace(&client, &cwd).await?;
        let skills_workspace_id = workspace_id.clone();
        let skills_root_id = root_id.clone();
        let (initial_provider, initial_model) = match ModelRef::parse(&model) {
            Ok(model_ref) if roder_api::is_built_in_backend(&model_ref.backend) => {
                (Some(model_ref.provider), model_ref.model_id)
            }
            _ => (None, model.clone()),
        };
        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "thread/start".to_string(),
            params: Some(
                serde_json::to_value(ThreadStartParams {
                    selection: None,
                    workspace_id,
                    root_id: Some(root_id),
                    model: (!initial_model.trim().is_empty()).then(|| initial_model.clone()),
                    model_provider: initial_provider,
                    reasoning: None,
                    cwd: None,
                    tool_allowlist: None,
                    service_tier: None,
                    developer_instructions: None,
                    external_tools: None,
                    mcp_auth_token: None,
                    runner: None,
                    ephemeral: false,
                })
                .unwrap(),
            ),
        };

        let res = client.send_request(req).await;
        let started = if let Some(result) = res.result {
            serde_json::from_value::<ThreadStartResult>(result)?
        } else {
            anyhow::bail!("failed to create thread: {:?}", res.error);
        };

        let selected_model = if !started.thread.model.trim().is_empty() {
            started.thread.model.clone()
        } else if !started.model.trim().is_empty() {
            started.model.clone()
        } else {
            initial_model.clone()
        };
        let checkout = surface::checkout(&started.thread);
        let image_origin = if project.ssh_path().is_some() {
            media::ImageOrigin::Ssh
        } else {
            media::ImageOrigin::from_thread(&started.thread)
        };
        let mut app = Self::from_thread_parts(
            client,
            remote_panel_server,
            project,
            ThreadParts {
                thread_id: started.thread.id,
                provider: started.model_provider,
                thread_model: selected_model,
                requested_model: initial_model,
                reasoning: started.reasoning,
                thread_title: None,
                thread_message_count: 0,
            },
        )
        .await?;
        app.startup_events = Some(startup_events);
        app.native_models
            .set_route(started.thread.selection_mode.as_ref());
        app.timeline.set_image_origin(image_origin);
        app.thread_checkout = checkout;
        app.workspace_id = Some(skills_workspace_id);
        app.root_id = Some(skills_root_id);

        match startup {
            TuiStartup::NewThread => {}
            TuiStartup::ResumeMenu => {
                app.open_resume_submenu().await;
            }
            TuiStartup::ResumeThread(thread_id) => {
                app.load_thread(thread_id).await;
            }
            TuiStartup::RoadmapOpen { path } => {
                app.enter_roadmap_mode(path);
            }
            TuiStartup::TeamAttach { .. } => {}
        }

        Ok(app)
    }
}

impl<C: AppClient> TuiApp<C> {
    pub async fn attach_desktop_pairing(
        &mut self,
        client: roder_app_client::RemoteAppClient,
    ) -> anyhow::Result<()> {
        self.remote_panel.attach(client).await
    }
}
