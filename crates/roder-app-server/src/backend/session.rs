use super::events::{SessionEventSink, TurnEnd, emit_event, finish_turn};
use super::model_ref::{split_backend_model, wire_model};
use super::*;
use roder_api::BACKEND_PI;
use roder_api::backend::BackendEvent;
use roder_api::events::BackendModelUpdated;

pub(super) fn backend_message(
    prompt: Option<String>,
    input: Vec<TurnInputItem>,
) -> anyhow::Result<UserMessage> {
    anyhow::ensure!(
        input.iter().all(|item| match item.kind.as_str() {
            "text" => item.path.is_none() && item.image_url.is_none(),
            "image" => item.path.is_none() && item.image_url.is_some(),
            _ => false,
        }),
        "external backends accept text and inline images, not file paths or other input items"
    );
    Ok(UserMessage::with_images(
        crate::protocol_contract::protocol_turn_message(&input, prompt),
        crate::protocol_contract::protocol_turn_images(&input),
    ))
}

pub(super) async fn run_session(
    backend_id: &'static str,
    mut session: Box<dyn AgentBackendSession>,
    mut commands: mpsc::Receiver<Command>,
    thread: Arc<RwLock<Thread>>,
    runtime: Arc<Runtime>,
    routes: Arc<crate::backend::RequestRoutes>,
    ephemeral: bool,
) {
    let thread_id = session.thread_id().to_owned();
    let pi_session = backend_id == BACKEND_PI;
    let mut turn_id = String::new();
    let mut output = HashMap::<String, String>::new();
    let mut usage = None;
    let events = SessionEventSink {
        runtime: &runtime,
        ephemeral,
    };
    loop {
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else {
                    let _ = session.shutdown().await;
                    break;
                };
                match command {
                    Command::Send(message, mode, model, reasoning, reply) => {
                        let cfg = runtime.status().await;
                        let (budget_provider, budget_model) = model
                            .as_deref()
                            .map(|selected| split_backend_model(backend_id, selected, &[]))
                            .unwrap_or_else(|| split_backend_model(backend_id, session.model(), &[]));
                        // Claude Code's own aliases, such as `opus`, are only
                        // catalogued under its provider.
                        let budget_provider = if backend_id == roder_api::BACKEND_CLAUDE_CODE {
                            roder_api::catalog::PROVIDER_CLAUDE_CODE.to_owned()
                        } else {
                            budget_provider
                        };
                        // Pi cannot enforce the other modes. For an omitted
                        // override, use the current policy rather than the one
                        // captured when the process was started.
                        let mode = mode.or_else(|| pi_session.then_some(cfg.policy_mode));
                        let budget =
                            roder_core::model_context_budgets(&cfg, &budget_provider, &budget_model);
                        let configured = if let Some((window, threshold)) = budget {
                            session.set_context_budget(window, threshold).await
                        } else {
                            Ok(())
                        };
                        let result = match configured {
                            Ok(()) => session.send_message(message.clone(), mode, model, reasoning).await,
                            Err(error) => Err(error),
                        };
                        if let Ok(id) = &result && *id != turn_id {
                            turn_id = id.clone();
                            let mut thread = thread.write().await;
                            if pi_session || backend_id == roder_api::BACKEND_CLAUDE_CODE {
                                update_thread_model(backend_id, &mut thread, &*session, &runtime, Some(id));
                            }
                            thread.message_count = Some(thread.message_count.unwrap_or(0) + 1);
                            if thread.preview.is_empty() { thread.preview = message.text.chars().take(80).collect(); }
                            thread.turns.get_or_insert_with(Vec::new).push(Turn {
                                id: id.clone(), items: vec![Item::UserMessage { id: format!("{id}-user"), text: message.text, images: message.images, status: None }],
                                items_view: "full".into(), status: "inProgress".into(), error: None,
                                started_at: Some(OffsetDateTime::now_utc().unix_timestamp()), completed_at: None,
                                duration_ms: None, usage: None, finish_reason: None,
                            });
                        }
                        let _ = reply.send(result);
                    }
                    Command::Steer(expected, message, reply) => {
                        let result = async {
                            anyhow::ensure!(!turn_id.is_empty(), "no active turn to steer");
                            anyhow::ensure!(
                                expected == turn_id,
                                "active turn changed while steering"
                            );
                            let id = session.steer_message(message).await?;
                            anyhow::ensure!(id == turn_id, "active turn changed while steering");
                            Ok(id)
                        }.await;
                        let _ = reply.send(result);
                    }
                    Command::FollowUp(expected, message, reply) => {
                        let result = if turn_id.is_empty() || expected != turn_id {
                            Err(anyhow::anyhow!("no matching active turn for a follow-up"))
                        } else {
                            session.follow_up_message(message).await
                        };
                        let _ = reply.send(result);
                    }
                    Command::ClearQueue(expected, reply) => {
                        let result = if turn_id.is_empty() || expected != turn_id {
                            Err(anyhow::anyhow!("no matching active turn for clearing the queue"))
                        } else {
                            session.clear_queue().await
                        };
                        let _ = reply.send(result);
                    }
                    Command::AbortRetry(expected, reply) => {
                        let result = if turn_id.is_empty() || expected != turn_id {
                            Err(anyhow::anyhow!("no matching active turn for cancelling a retry"))
                        } else {
                            session.abort_retry().await
                        };
                        let _ = reply.send(result);
                    }
                    Command::Interrupt(expected, reply) => {
                        let result = if expected.is_some_and(|expected| turn_id != expected) {
                            Err(anyhow::anyhow!("active backend turn changed"))
                        } else {
                            session.interrupt_with_queue().await
                        };
                        let _ = reply.send(result);
                    }
                    Command::TerminalRead(reply) => {
                        let result = session.terminal_frame().await;
                        if result.is_ok() {
                            let snapshot = session.snapshot();
                            let mut thread = thread.write().await;
                            if thread.preview.is_empty() {
                                thread.preview = snapshot.preview;
                            }
                            thread.updated_at = thread.updated_at.max(snapshot.updated_at);
                        }
                        let _ = reply.send(result);
                    }
                    Command::TerminalInput(input, reply) => { let _ = reply.send(session.terminal_input(input).await); }
                    Command::TerminalResize(columns, rows, reply) => {
                        let _ = reply.send(session.terminal_resize(columns, rows).await);
                    }
                    Command::Shutdown(reply) => {
                        let result = session.shutdown().await;
                        drop(session);
                        if !turn_id.is_empty() {
                            emit_event(
                                BackendEvent::TurnFinished { turn_id: turn_id.clone(), status: "interrupted".into() },
                                &thread_id, &mut turn_id, &mut output, &mut usage, &thread, &events, &routes,
                            ).await;
                        }
                        let _ = reply.send(result);
                        break;
                    }
                    Command::ListCommands(reply) => {
                        let _ = reply.send(session.list_commands().await);
                    }
                    Command::BranchPoints(reply) => {
                        let _ = reply.send(session.branch_points().await);
                    }
                    Command::SessionEntries(cursor, limit, reply) => {
                        let _ = reply.send(session.session_entries(cursor.as_deref(), limit).await);
                    }
                    Command::SelectModel(provider, model, reasoning, reply) => {
                        let wire = wire_model(backend_id, &provider, &model);
                        let result = session.select_model(Some(wire), Some(reasoning)).await;
                        let result = match result {
                            Ok(()) => {
                                update_thread_model(
                                    backend_id,
                                    &mut *thread.write().await,
                                    &*session,
                                    &runtime,
                                    None,
                                );
                                let (applied_provider, applied_model) =
                                    split_backend_model(backend_id, session.model(), &[]);
                                Ok(SelectedBackendModel {
                                    provider: applied_provider,
                                    model: applied_model,
                                    reasoning: session.reasoning().to_owned(),
                                })
                            }
                            Err(error) => Err(error),
                        };
                        let _ = reply.send(result);
                    }
                    Command::Rename(name, reply) => {
                        let result = session.rename(&name).await;
                        if let Ok(name) = &result {
                            let mut thread = thread.write().await;
                            thread.name = Some(name.clone());
                            thread.updated_at = thread.updated_at.max(session.snapshot().updated_at);
                        }
                        let _ = reply.send(result);
                    }
                    Command::Stats(reply) => {
                        let _ = reply.send(session.session_stats().await);
                    }
                    Command::Automation(update, reply) => {
                        let _ = reply.send(session.automation(update).await);
                    }
                    Command::QueueModes(reply) => {
                        let _ = reply.send(session.queue_modes().await);
                    }
                    Command::SetQueueModes(update, reply) => {
                        let _ = reply.send(session.set_queue_modes(update).await);
                    }
                    Command::ExportHtml(reply) => {
                        let _ = reply.send(session.export_html().await);
                    }
                    Command::Compact(hint, reply) => {
                        let mode = runtime.status().await.policy_mode;
                        let _ = reply.send(session.compact(hint, mode).await);
                    }
                    Command::Archive(reply) => {
                        let result = session.archive().await;
                        let success = result.is_ok();
                        let _ = reply.send(result);
                        if success { break; }
                    }
                    Command::Approve(id, approved, reply) => {
                        let result = session.approve(&id, approved).await;
                        if result.is_ok() {
                            routes.write().await.remove(&id);
                            events.emit(RoderEvent::ApprovalResolved(ApprovalResolved {
                            thread_id: thread_id.clone(), turn_id: turn_id.clone(), approval_id: id.clone(),
                            tool_id: id, tool_name: "Agent tool".into(), approved,
                            timestamp: OffsetDateTime::now_utc(),
                            })).await;
                        }
                        let _ = reply.send(result);
                    }
                    Command::Answer(id, answers, reply) => {
                        let result = session.answer(&id, answers.clone()).await;
                        if result.is_ok() {
                            routes.write().await.remove(&id);
                            events.emit(RoderEvent::UserInputResolved(UserInputResolved {
                            thread_id: thread_id.clone(), turn_id: turn_id.clone(), request_id: id,
                            answers: json!(answers), timestamp: OffsetDateTime::now_utc(),
                            })).await;
                        }
                        let _ = reply.send(result);
                    }
                }
            },
            event = session.next_event() => match event {
                Ok(event) => {
                    if let BackendEvent::TurnFinished { turn_id: finished, .. } = &event
                        && pi_session
                        && session.refresh_model_selection().await.is_ok()
                    {
                        update_thread_model(
                            backend_id,
                            &mut *thread.write().await,
                            &*session,
                            &runtime,
                            Some(finished),
                        );
                    }
                    emit_event(event, &thread_id, &mut turn_id, &mut output, &mut usage, &thread, &events, &routes).await;
                }
                Err(err) => {
                    if !turn_id.is_empty() {
                        let event = finish_turn(
                            &thread, &events, &routes, turn_id, TurnEnd::Disconnected(err.to_string()),
                            usage.take(), OffsetDateTime::now_utc(),
                        ).await;
                        commands.close();
                        events.emit(event).await;
                    }
                    break;
                }
            },
            else => break,
        }
    }
}

fn update_thread_model(
    backend_id: &'static str,
    thread: &mut Thread,
    session: &dyn AgentBackendSession,
    runtime: &Runtime,
    turn_id: Option<&str>,
) {
    let (provider, model) = split_backend_model(backend_id, session.model(), &[]);
    let selection =
        ModelSelectionMode::manual(&provider, &model, Some(session.reasoning().to_owned()));
    if thread.model_provider == provider
        && thread.model == model
        && thread.selection_mode.as_ref() == Some(&selection)
    {
        return;
    }
    thread.model_provider = provider;
    thread.model = model;
    thread.selection_mode = Some(selection);
    runtime
        .bus
        .emit(RoderEvent::BackendModelUpdated(BackendModelUpdated {
            thread_id: thread.id.clone(),
            turn_id: turn_id.map(str::to_owned),
            model_provider: thread.model_provider.clone(),
            model: thread.model.clone(),
            reasoning: session.reasoning().to_owned(),
        }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use roder_api::backend::BackendThreadSnapshot;
    use roder_api::extension::ExtensionRegistryBuilder;
    use roder_core::{RuntimeConfig, fake_provider::FakeInferenceEngine};
    use std::collections::VecDeque;

    struct FailingSession {
        events: VecDeque<anyhow::Result<BackendEvent>>,
    }

    #[async_trait]
    impl AgentBackendSession for FailingSession {
        fn thread_id(&self) -> &str {
            "thread-1"
        }
        fn model(&self) -> &str {
            "model-1"
        }
        fn reasoning(&self) -> &str {
            ""
        }
        fn snapshot(&self) -> BackendThreadSnapshot {
            BackendThreadSnapshot::default()
        }
        async fn send(
            &mut self,
            _text: String,
            _policy_mode: Option<PolicyMode>,
            _model: Option<String>,
            _reasoning: Option<String>,
        ) -> anyhow::Result<String> {
            self.events.push_back(Ok(BackendEvent::TurnStarted {
                turn_id: "turn-1".into(),
            }));
            self.events
                .push_back(Err(anyhow::anyhow!("ACP stream disconnected")));
            Ok("turn-1".into())
        }
        async fn interrupt(&mut self) -> anyhow::Result<()> {
            Ok(())
        }
        async fn archive(&mut self) -> anyhow::Result<()> {
            Ok(())
        }
        async fn approve(&mut self, _request_id: &str, _approved: bool) -> anyhow::Result<()> {
            Ok(())
        }
        async fn answer(
            &mut self,
            _request_id: &str,
            _answers: Vec<(String, String)>,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        async fn next_event(&mut self) -> anyhow::Result<BackendEvent> {
            match self.events.pop_front() {
                Some(item) => item,
                None => std::future::pending().await,
            }
        }
    }

    #[tokio::test]
    async fn backend_stream_error_marks_thread_idle_and_records_turn_error() {
        let mut builder = ExtensionRegistryBuilder::new();
        builder.inference_engine(Arc::new(FakeInferenceEngine));
        let runtime =
            Arc::new(Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap());
        let mut events = runtime.subscribe_events();
        let thread: Thread = serde_json::from_value(json!({
            "id": "thread-1",
            "preview": "",
            "modelProvider": "antigravity",
            "model": "model-1",
            "createdAt": 0,
            "updatedAt": 0,
            "status": {"type": "idle", "activeTurnId": null, "activeFlags": []},
            "cwd": "/tmp"
        }))
        .unwrap();
        let thread = Arc::new(RwLock::new(thread));
        let routes = Arc::new(RwLock::new(HashMap::new()));
        let (tx, rx) = mpsc::channel(8);

        let handle = tokio::spawn(run_session(
            "antigravity",
            Box::new(FailingSession {
                events: VecDeque::new(),
            }),
            rx,
            thread.clone(),
            runtime,
            routes,
            false,
        ));

        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(Command::Send(
            UserMessage::text("hello"),
            None,
            None,
            None,
            reply_tx,
        ))
        .await
        .unwrap();
        assert_eq!(reply_rx.await.unwrap().unwrap(), "turn-1");

        handle.await.unwrap();

        let thread = thread.read().await;
        assert_eq!(thread.status.kind, "idle");
        assert!(thread.status.active_flags.is_empty());
        assert_eq!(thread.status.active_turn_id, None);
        let turn = thread
            .turns
            .as_ref()
            .unwrap()
            .iter()
            .find(|turn| turn.id == "turn-1")
            .unwrap();
        assert_eq!(turn.status, "failed");
        assert_eq!(turn.error, Some(json!("ACP stream disconnected")));
        assert!(turn.completed_at.is_some());

        let mut failed_event = None;
        while let Ok(envelope) = events.try_recv() {
            if let RoderEvent::TurnFailed(failed) = envelope.event {
                failed_event = Some(failed);
            }
        }
        let failed_event = failed_event.expect("TurnFailed event emitted");
        assert_eq!(failed_event.thread_id, "thread-1");
        assert_eq!(failed_event.turn_id, "turn-1");
        assert_eq!(failed_event.error, "ACP stream disconnected");
        assert_eq!(
            failed_event.error_kind.as_deref(),
            Some("backend_disconnected")
        );
    }
}
