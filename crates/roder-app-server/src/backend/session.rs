use super::events::emit_event;
use super::*;
use roder_api::backend::BackendEvent;

pub(super) fn prompt_text(prompt: Option<String>, input: Vec<TurnInputItem>) -> String {
    prompt.unwrap_or_else(|| {
        input
            .into_iter()
            .filter_map(|item| item.text)
            .collect::<Vec<_>>()
            .join("\n")
    })
}

pub(super) async fn run_session(
    mut session: Box<dyn AgentBackendSession>,
    mut commands: mpsc::Receiver<Command>,
    thread: Arc<RwLock<Thread>>,
    runtime: Arc<Runtime>,
    routes: Arc<RwLock<HashMap<String, String>>>,
) {
    let thread_id = session.thread_id().to_owned();
    let mut turn_id = String::new();
    let mut output = HashMap::<String, String>::new();
    let mut usage = None;
    loop {
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else {
                    let _ = session.shutdown().await;
                    break;
                };
                match command {
                    Command::Send(text, mode, model, reasoning, reply) => {
                        let cfg = runtime.status().await;
                        let selected_model = model.as_deref().unwrap_or_else(|| session.model());
                        let provider = thread.read().await.model_provider.clone();
                        let budget = roder_core::model_context_budgets(&cfg, &provider, selected_model);
                        let configured = if let Some((window, threshold)) = budget {
                            session.set_context_budget(window, threshold).await
                        } else {
                            Ok(())
                        };
                        let result = match configured {
                            Ok(()) => session.send(text.clone(), mode, model, reasoning).await,
                            Err(error) => Err(error),
                        };
                        if let Ok(id) = &result {
                            turn_id = id.clone();
                            let mut thread = thread.write().await;
                            thread.message_count = Some(thread.message_count.unwrap_or(0) + 1);
                            if thread.preview.is_empty() { thread.preview = text.chars().take(80).collect(); }
                            thread.turns.get_or_insert_with(Vec::new).push(Turn {
                                id: id.clone(), items: vec![Item::UserMessage { id: format!("{id}-user"), text, images: vec![], status: None }],
                                items_view: "full".into(), status: "inProgress".into(), error: None,
                                started_at: Some(OffsetDateTime::now_utc().unix_timestamp()), completed_at: None,
                                duration_ms: None, usage: None, finish_reason: None,
                            });
                        }
                        let _ = reply.send(result);
                    }
                    Command::Interrupt(expected, reply) => {
                        let result = if expected.is_some_and(|expected| turn_id != expected) {
                            Err(anyhow::anyhow!("active backend turn changed"))
                        } else {
                            session.interrupt().await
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
                                &thread_id, &mut turn_id, &mut output, &mut usage, &thread, &runtime, &routes,
                            ).await;
                        }
                        let _ = reply.send(result);
                        break;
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
                            let _ = runtime.emit(RoderEvent::ApprovalResolved(ApprovalResolved {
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
                            let _ = runtime.emit(RoderEvent::UserInputResolved(UserInputResolved {
                            thread_id: thread_id.clone(), turn_id: turn_id.clone(), request_id: id,
                            answers: json!(answers), timestamp: OffsetDateTime::now_utc(),
                            })).await;
                        }
                        let _ = reply.send(result);
                    }
                }
            },
            event = session.next_event() => match event {
                Ok(event) => emit_event(event, &thread_id, &mut turn_id, &mut output, &mut usage, &thread, &runtime, &routes).await,
                Err(err) => {
                    if !turn_id.is_empty() {
                        let _ = runtime.emit(RoderEvent::TurnFailed(TurnFailed {
                            thread_id, turn_id, error: err.to_string(), error_kind: Some("backend_disconnected".into()),
                            usage: None, timestamp: OffsetDateTime::now_utc(),
                        })).await;
                    }
                    break;
                }
            },
            else => break,
        }
    }
}
