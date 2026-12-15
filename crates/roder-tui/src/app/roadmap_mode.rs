use super::*;

pub(in crate::app) fn roadmap_slash_path(plan: &str) -> String {
    if plan.starts_with("roadmap/") {
        plan.to_string()
    } else if plan.ends_with(".md") {
        format!("roadmap/{plan}")
    } else {
        format!("roadmap/{plan}.md")
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) fn run_roadmap_slash_command(&mut self, args: &str) {
        let path = args
            .split_whitespace()
            .next()
            .filter(|value| !value.is_empty())
            .map(roadmap_slash_path);
        self.enter_roadmap_mode(path);
    }

    pub(in crate::app) async fn handle_roadmap_key(&mut self, key: KeyEvent) -> bool {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return false;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.roadmap_mode = None;
                self.push_event("left roadmapping mode".to_string());
                true
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_roadmap_focus(true);
                true
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_roadmap_focus(false);
                true
            }
            KeyCode::Tab => {
                if let Some(roadmap) = self.roadmap_mode.as_mut() {
                    let pane = roadmap.focus_next_pane();
                    self.push_event(format!("roadmap pane {}", pane.label()));
                }
                true
            }
            KeyCode::BackTab => {
                if let Some(roadmap) = self.roadmap_mode.as_mut() {
                    let pane = roadmap.focus_previous_pane();
                    self.push_event(format!("roadmap pane {}", pane.label()));
                }
                true
            }
            KeyCode::Char('t') => {
                if let Some(roadmap) = self.roadmap_mode.as_mut()
                    && let Some(thread_id) = roadmap.select_next_thread().map(str::to_string)
                {
                    self.push_event(format!("roadmap worker {thread_id}"));
                }
                true
            }
            KeyCode::Char('v') => {
                if let Some(roadmap) = self.roadmap_mode.as_mut() {
                    roadmap.validate_selected_document();
                    self.push_event("roadmap validated".to_string());
                }
                true
            }
            KeyCode::Char('s') => {
                let _ = self.spawn_roadmap_worker().await;
                true
            }
            KeyCode::Char('S') => {
                self.fan_out_roadmap_workers().await;
                true
            }
            KeyCode::Enter | KeyCode::Char('e') => {
                if self.roadmap_mode.as_ref().is_some_and(|roadmap| {
                    roadmap.focused_pane == crate::roadmap::RoadmapPaneFocus::Agents
                }) {
                    self.monitor_selected_roadmap_worker().await;
                } else {
                    self.execute_focused_roadmap_task().await;
                }
                true
            }
            _ => false,
        }
    }

    pub(in crate::app) fn move_roadmap_focus(&mut self, forward: bool) {
        let Some(roadmap) = self.roadmap_mode.as_mut() else {
            return;
        };
        match roadmap.focused_pane {
            crate::roadmap::RoadmapPaneFocus::Plans => {
                let result = if forward {
                    roadmap.focus_next_plan()
                } else {
                    roadmap.focus_previous_plan()
                }
                .map(|plan| plan.map(str::to_string));
                match result {
                    Ok(Some(plan)) => self.push_event(format!("roadmap plan {plan}")),
                    Ok(None) => {}
                    Err(err) => self.record_error(format!("roadmap plan navigation failed: {err}")),
                }
            }
            crate::roadmap::RoadmapPaneFocus::Tasks => {
                let task_id = if forward {
                    roadmap.focus_next_task()
                } else {
                    roadmap.focus_previous_task()
                }
                .map(str::to_string);
                if let Some(task_id) = task_id {
                    self.push_event(format!("roadmap focus {task_id}"));
                }
            }
            crate::roadmap::RoadmapPaneFocus::Agents => {
                let thread_id = if forward {
                    roadmap.select_next_thread()
                } else {
                    roadmap.select_previous_thread()
                }
                .map(str::to_string);
                if let Some(thread_id) = thread_id {
                    self.push_event(format!("roadmap worker {thread_id}"));
                }
            }
            crate::roadmap::RoadmapPaneFocus::TaskDetail
            | crate::roadmap::RoadmapPaneFocus::Validation
            | crate::roadmap::RoadmapPaneFocus::Activity => {
                let label = roadmap.focused_pane.label();
                if forward {
                    roadmap.scroll_focused_pane_down();
                } else {
                    roadmap.scroll_focused_pane_up();
                }
                self.push_event(format!("roadmap {label} scroll"));
            }
        }
    }

    pub(in crate::app) async fn spawn_roadmap_worker(&mut self) -> Option<ThreadAttachment> {
        let Some((path, task_id)) = self.selected_roadmap_task_ref() else {
            self.record_error("roadmap worker spawn needs a selected task".to_string());
            return None;
        };
        let thread = self.spawn_worker_for_task(&path, &task_id).await?;
        self.push_event(format!("spawned roadmap worker {}", thread.thread_id));
        Some(thread)
    }

    /// Fan out workers across every unchecked task that has no worker yet,
    /// bounded per keypress so one `S` cannot start an unreasonable fleet.
    pub(in crate::app) async fn fan_out_roadmap_workers(&mut self) {
        const FAN_OUT_LIMIT: usize = 8;
        let Some((path, task_ids)) = self.roadmap_mode.as_ref().and_then(|roadmap| {
            let path = roadmap.selected_plan.clone()?;
            Some((path, roadmap.fan_out_task_ids(FAN_OUT_LIMIT)))
        }) else {
            self.record_error("roadmap fan-out needs a selected plan".to_string());
            return;
        };
        if task_ids.is_empty() {
            self.push_event("roadmap fan-out: every unchecked task already has a worker".into());
            return;
        }
        let mut spawned = 0usize;
        for task_id in task_ids {
            if self.spawn_worker_for_task(&path, &task_id).await.is_some() {
                spawned += 1;
            }
        }
        self.push_event(format!("fan-out spawned {spawned} roadmap workers"));
    }

    pub(in crate::app) async fn spawn_worker_for_task(
        &mut self,
        path: &str,
        task_id: &str,
    ) -> Option<ThreadAttachment> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("roadmap/thread/spawn")),
                method: "roadmap/thread/spawn".to_string(),
                params: Some(serde_json::json!({
                    "path": path,
                    "taskId": task_id,
                })),
            })
            .await;
        match decode_response::<RoadmapThreadResponse>(res) {
            Ok(response) => {
                if let Some(roadmap) = self.roadmap_mode.as_mut() {
                    roadmap.selected_thread_id = Some(response.thread.thread_id.clone());
                    roadmap.attached_threads.push(response.thread.clone());
                }
                Some(response.thread)
            }
            Err(err) => {
                self.record_error(format!("roadmap worker spawn failed: {err}"));
                None
            }
        }
    }

    pub(in crate::app) async fn execute_focused_roadmap_task(&mut self) {
        let Some(roadmap) = self.roadmap_mode.as_ref() else {
            return;
        };
        let task = roadmap
            .focused_task_heading()
            .unwrap_or("focused roadmap task");
        let display = format!("Execute roadmap task: {task}");
        let message = roadmap.prompt_context(
            "Drive the focused roadmap task as the orchestrator. Delegate implementation to workers and spawn additional workers for independent ready tasks instead of doing the work in this thread. Steer attached workers, and update task state only with evidence.",
        );
        let pending = PendingPrompt::with_images(display, message, Vec::new());
        if self.active_turn_id.is_some() {
            self.steer_prepared_prompt(pending);
        } else {
            self.start_prepared_prompt(pending).await;
        }
    }

    pub(in crate::app) async fn monitor_selected_roadmap_worker(&mut self) {
        let Some((thread_id, task_id)) = self.roadmap_mode.as_ref().and_then(|roadmap| {
            let thread_id = roadmap.selected_thread_id.clone()?;
            let task_id = roadmap
                .attached_threads
                .iter()
                .find(|thread| thread.thread_id == thread_id)
                .and_then(|thread| thread.task_id.clone())
                .or_else(|| roadmap.focused_task_id.clone());
            Some((thread_id, task_id))
        }) else {
            self.record_error("roadmap worker monitor needs a selected worker".to_string());
            return;
        };
        match thread_resume::read_thread(&self.client, &thread_id).await {
            Ok(read) => match read.thread {
                Some(thread) => {
                    if !self.prepare_thread_policy(&thread.id).await {
                        return;
                    }
                    self.roadmap_mode = None;
                    self.apply_resumed_thread(thread, read.lifecycle, read.before);
                    self.timeline.push_system(format!(
                        "monitoring roadmap worker {}.",
                        short_id(&thread_id)
                    ));
                    self.push_event(format!(
                        "monitoring roadmap worker {}",
                        short_id(&thread_id)
                    ));
                }
                None => {
                    self.push_event(format!(
                        "roadmap worker {} had no thread; spawning replacement",
                        short_id(&thread_id)
                    ));
                    if let Some(task_id) = task_id
                        && let Some(roadmap) = self.roadmap_mode.as_mut()
                    {
                        roadmap.focused_task_id = Some(task_id);
                    }
                    let Some(thread) = self.spawn_roadmap_worker().await else {
                        self.record_error(format!(
                            "roadmap worker thread not found: {}",
                            short_id(&thread_id)
                        ));
                        return;
                    };
                    match thread_resume::read_thread(&self.client, &thread.thread_id).await {
                        Ok(read) => match read.thread {
                            Some(protocol_thread) => {
                                if !self.prepare_thread_policy(&protocol_thread.id).await {
                                    return;
                                }
                                let replacement_id = thread.thread_id.clone();
                                self.roadmap_mode = None;
                                self.apply_resumed_thread(
                                    protocol_thread,
                                    read.lifecycle,
                                    read.before,
                                );
                                self.timeline.push_system(format!(
                                    "monitoring replacement roadmap worker {}.",
                                    short_id(&replacement_id)
                                ));
                                self.push_event(format!(
                                    "monitoring replacement roadmap worker {}",
                                    short_id(&replacement_id)
                                ));
                            }
                            None => self.record_error(format!(
                                "replacement roadmap worker thread not found: {}",
                                short_id(&thread.thread_id)
                            )),
                        },
                        Err(err) => self.record_error(format!(
                            "replacement roadmap worker monitor failed: {err}"
                        )),
                    }
                }
            },
            Err(err) => self.record_error(format!("roadmap worker monitor failed: {err}")),
        }
    }

    pub(in crate::app) fn selected_roadmap_task_ref(&self) -> Option<(String, String)> {
        let roadmap = self.roadmap_mode.as_ref()?;
        Some((
            roadmap.selected_plan.clone()?,
            roadmap.focused_task_id.clone()?,
        ))
    }

    pub(in crate::app) fn roadmap_document(&mut self, area: Rect) -> Paragraph<'static> {
        self.selectable_lines = Vec::new();
        let mut text = self
            .roadmap_mode
            .as_ref()
            .map(RoadmapModeState::render_text)
            .unwrap_or_else(|| Text::from("Roadmap mode"));
        let activity = self
            .timeline
            .render_with_frame(self.theme, area, self.animation_frame);
        if !activity.text.lines.is_empty() {
            text.lines.push(Line::from(""));
            text.lines.push(Line::from("Activity Evidence"));
            text.lines.extend(activity.text.lines.into_iter().take(6));
        }
        Paragraph::new(text)
            .style(self.theme.text())
            .wrap(Wrap { trim: false })
    }
}
