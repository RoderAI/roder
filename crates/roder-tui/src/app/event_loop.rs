use super::*;

pub(in crate::app) fn spinner_frame(spinner: WorkingSpinner, frame: u64) -> &'static str {
    let frames = spinner.frames();
    frames[(frame as usize) % frames.len()]
}

pub(in crate::app) fn padded_spinner_frame(spinner: WorkingSpinner, frame: u64) -> String {
    let frame = spinner_frame(spinner, frame);
    let width = spinner_frame_width(spinner);
    format!("{frame:<width$}")
}

pub(in crate::app) fn spinner_frame_width(spinner: WorkingSpinner) -> usize {
    spinner
        .frames()
        .iter()
        .map(|frame| frame.chars().count())
        .max()
        .unwrap_or(0)
}

pub(in crate::app) fn top_status_animation_interval() -> Duration {
    Duration::from_nanos(1_000_000_000 / TOP_STATUS_ANIMATION_FPS)
}

pub(in crate::app) fn top_status_animation_poll_timeout(
    next_tick: Instant,
    now: Instant,
) -> Duration {
    next_tick.saturating_duration_since(now)
}

pub(in crate::app) fn advance_top_status_animation(
    frame: &mut u64,
    next_tick: &mut Instant,
    now: Instant,
) {
    if now < *next_tick {
        return;
    }
    *frame = frame.wrapping_add(1);
    *next_tick = now + top_status_animation_interval();
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub async fn run(&mut self) -> anyhow::Result<()> {
        self.run_with_options(TuiRunOptions::default()).await
    }

    /// Bring the remote listener back up when a browser has been paired before.
    ///
    /// A paired extension stores the endpoint and token and reconnects on its
    /// own, but only if something is listening — without this the user would
    /// have to run `/remote start` by hand after every launch, which is the same
    /// friction persisting the token was meant to remove. Nothing is started
    /// until the user has paired at least once (no pairing file, no listener),
    /// and the listener reuses the remembered loopback port and token.
    pub(in crate::app) async fn resume_browser_pairing(&mut self) {
        if self.remote_panel.is_attached()
            || self.remote_panel.is_running()
            || !roder_app_client::remote::pairing::exists()
        {
            return;
        }
        match self.remote_panel.start().await {
            Ok(()) => {
                let preview = self
                    .remote_panel
                    .snapshot()
                    .token_preview
                    .unwrap_or_default();
                self.push_event(format!("resumed browser pairing (token {preview})"));
            }
            // A failure here is not fatal: the user can still run /chrome pair.
            Err(err) => self.push_event(format!("could not resume browser pairing: {err}")),
        }
    }

    pub async fn run_with_options(&mut self, options: TuiRunOptions) -> anyhow::Result<()> {
        let mut session = TerminalSession::enter()?;
        let result = self
            .run_surface(surface::Surface::Terminal(&mut session), options)
            .await;
        session.restore()?;
        result
    }

    pub async fn run_native(
        &mut self,
        surface: &mut NativeSurface,
        options: TuiRunOptions,
    ) -> anyhow::Result<()> {
        self.run_surface(surface::Surface::Native(surface), options)
            .await
    }

    async fn run_surface(
        &mut self,
        mut surface: surface::Surface<'_>,
        options: TuiRunOptions,
    ) -> anyhow::Result<()> {
        self.resume_browser_pairing().await;
        for warning in std::mem::take(&mut self.startup_warnings) {
            self.push_event(warning);
        }
        let mut rex_status = match surface {
            surface::Surface::Terminal(_) => rex_status::RexStatus::detect(),
            surface::Surface::Native(_) => None,
        };
        let mut recorder = OptionalInputRecorder {
            recorder: options.transcript_recorder.clone(),
        };
        let clock = SystemClock;

        let mut rx = self
            .startup_events
            .take()
            .unwrap_or_else(|| self.client.subscribe_events());
        let mut next_animation_tick = clock.now() + top_status_animation_interval();

        let terminal = matches!(surface, surface::Surface::Terminal(_));
        let mut needs_redraw = true;
        loop {
            if self.requested_agent_backend.is_some() {
                break;
            }
            let now = clock.now();
            // Capture animated/active state before the per-iteration mutations
            // so a transition that *ends* an animation (e.g. voice transcription
            // finishing, or the watchdog clearing a stuck turn) still triggers
            // one final redraw of the resulting state.
            let live_before = terminal && self.is_ui_live();
            advance_top_status_animation(&mut self.animation_frame, &mut next_animation_tick, now);
            let anim_changed = terminal && self.tick_streaming_animations(now, surface.width()?);
            self.recover_stuck_turn_if_needed(now);
            needs_redraw |= self.finish_turn_requests_if_ready().await;
            needs_redraw |= self.poll_prompt_receipt().await;
            needs_redraw |= self.poll_source_copy_completion().await;
            needs_redraw |= self.poll_older_resume_history().await;
            needs_redraw |= self.poll_native_models().await;
            needs_redraw |= self.poll_claude_menu(now).await;
            if self.claude_menu.is_none() {
                needs_redraw |= self.submit_next_queued_prompt().await;
            }
            if terminal {
                let images_visible = self.transcript_unobscured();
                needs_redraw |= self.timeline.set_image_previews_visible(images_visible);
                needs_redraw |= self.timeline.update_image_previews(self.last_frame_width);
            }
            let prior_dictation = self.voice.dictation();
            self.poll_voice_recording(now);
            self.finish_voice_transcription_if_ready().await;
            needs_redraw |= self.voice.dictation() != prior_dictation;
            // Reflect the latest turn state onto the terminal's native progress
            // indicator (OSC 9;4). No-op when the state is unchanged.
            if let surface::Surface::Terminal(session) = &mut surface {
                let _ = self.progress.flush(session.terminal_mut().backend_mut());
                let _ = self
                    .backend_ui
                    .flush_title(session.terminal_mut().backend_mut());
            }
            if let Some(rex_status) = &mut rex_status {
                let _ = rex_status.report(
                    self.thread_title.as_deref(),
                    short_id(&self.thread_id),
                    self.progress.desired(),
                );
            }
            let live = terminal && self.is_ui_live();
            // Only repaint when something changed or an animation is in flight.
            // When fully idle this lets the loop stop repainting at the status
            // animation cadence, which over a long idle period removes a
            // continuous stream of full-frame renders. `record_ui_frames` forces
            // a frame every iteration so transcript recordings stay complete.
            if needs_redraw || live || live_before || anim_changed || options.record_ui_frames {
                match &mut surface {
                    surface::Surface::Native(host) => host.publish(self.native_view_state()),
                    surface::Surface::Terminal(session) => {
                        session.terminal_mut().draw(|f| {
                            self.render(f);
                            if options.record_ui_frames
                                && let Some(recorder) = &options.transcript_recorder
                            {
                                let frame = frame_snapshot::recorded_frame(f.buffer_mut(), true);
                                let (seq, at_ms) = recorder.next_seq_at_ms();
                                let _ = recorder.push(ApiTranscriptRecord::UiFrame {
                                    seq,
                                    at_ms,
                                    frame,
                                });
                            }
                            self.transcript_links.encode_osc8(f.buffer_mut());
                        })?;
                    }
                }
                needs_redraw = false;
            }

            // While anything is animating, poll at the animation cadence; when
            // idle, block on input for longer instead of spinning. Backend
            // events are still drained within this interval, and any keystroke
            // wakes the poll immediately.
            let poll_timeout = if self.claude_menu.is_some() {
                IDLE_POLL_TIMEOUT.min(Duration::from_millis(100))
            } else if !terminal && (self.is_ui_live() || self.native_models.loading) {
                Duration::from_millis(30)
            } else if self.is_ui_live() {
                self.animation_poll_timeout(next_animation_tick, clock.now())
            } else {
                IDLE_POLL_TIMEOUT
            };
            match surface.input(poll_timeout)? {
                surface::Input::Native(NativeInput::PanelAction {
                    request_id,
                    title,
                    index,
                    label,
                }) => {
                    if let surface::Surface::Native(host) = &mut surface
                        && self
                            .run_native_panel_action(host, title, request_id, index, label)
                            .await
                    {
                        break;
                    }
                    needs_redraw = true;
                }
                surface::Input::Native(command) => {
                    if let surface::Surface::Native(host) = &mut surface {
                        self.handle_native_command(command, host).await;
                    }
                    needs_redraw = true;
                }
                surface::Input::Idle => {}
                surface::Input::Closed => break,
                surface::Input::Event(event) => {
                    if let Some(record) = crate::runtime_io::recorded_ui_input_from_event(&event) {
                        recorder.record_input(record)?;
                    }
                    needs_redraw = true;
                    let quit = match &mut surface {
                        surface::Surface::Native(host) => {
                            self.handle_input_event_on(event, Some(host)).await
                        }
                        surface::Surface::Terminal(_) => self.handle_input_event(event).await,
                    };
                    if quit {
                        break;
                    }
                }
            }
            if self.drain_server_events(&mut rx, &clock).await {
                needs_redraw = true;
            }
        }

        self.voice.cancel();
        // Ask the backend to stop any in-flight turn before we tear
        // the terminal down. Providers (e.g. Claude Code) spawn a CLI subprocess
        // whose runtime tasks would otherwise keep the process alive after exit,
        // forcing a second Ctrl+C. Sending `turn/interrupt` lets the runtime
        // cancel the inference stream and drop the child's reader task. The
        // local CLI invokes `runtime/drain` after terminal restoration, where a
        // bounded wait cannot leave the terminal in raw mode.
        if matches!(surface, surface::Surface::Terminal(_)) {
            self.shutdown_active_turn().await;
        }

        // Clear the progress indicator before we tear down the terminal so we
        // never leave a stale loader in the tab bar / Dock after exit.
        if let surface::Surface::Terminal(session) = &mut surface {
            let _ = self.progress.clear(session.terminal_mut().backend_mut());
            self.backend_ui.reset();
            let _ = self
                .backend_ui
                .flush_title(session.terminal_mut().backend_mut());
        }
        if let Some(rex_status) = &mut rex_status {
            let _ = rex_status.clear();
        }
        Ok(())
    }

    /// On exit, interrupt the focused thread's active turn if one is running.
    /// This is fire-and-forget: we do not surface timeline/system messages
    /// because the UI is already being torn down. The bounded drain gives the
    /// backend a brief window to act on the interrupt before the process exits.
    pub(in crate::app) async fn shutdown_active_turn(&mut self) {
        let Some(turn_id) = self.active_turn_id.clone() else {
            return;
        };
        let params = self.interrupt_params(turn_id);
        let _ = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("interrupt-on-exit")),
                method: "turn/interrupt".to_string(),
                params: Some(serde_json::to_value(params).unwrap()),
            })
            .await;
    }

    pub(in crate::app) async fn interrupt_active_turn(&mut self) {
        let Some(turn_id) = self.active_turn_id.clone() else {
            self.timeline
                .push_system("no running turn to interrupt.".to_string());
            return;
        };
        let params = self.interrupt_params(turn_id);
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("interrupt")),
                method: "turn/interrupt".to_string(),
                params: Some(serde_json::to_value(params).unwrap()),
            })
            .await;
        if let Some(err) = res.error {
            self.record_error(format!("interrupt failed: {}", err.message));
        } else {
            if let Some(cleared) = res
                .result
                .and_then(|result| serde_json::from_value::<TurnInterruptResult>(result).ok())
                .and_then(|result| result.cleared_queue)
            {
                self.restore_pi_queue(cleared);
            }
            self.push_event("interrupt requested".to_string());
        }
    }

    pub(in crate::app) fn interrupt_params(&self, turn_id: String) -> TurnInterruptParams {
        TurnInterruptParams {
            thread_id: self.focused_thread_id().to_string(),
            turn_id: Some(turn_id),
        }
    }

    pub(in crate::app) fn focused_thread_id(&self) -> &str {
        if let Some(thread_id) = self
            .roadmap_mode
            .as_ref()
            .and_then(|roadmap| roadmap.selected_thread_id.as_deref())
        {
            return thread_id;
        }
        self.team_ui.focused_thread_id(&self.thread_id)
    }

    pub(in crate::app) fn cycle_team_focus(&mut self, next: bool) {
        self.save_focused_team_timeline();
        let changed = if next {
            self.team_ui.focus_next()
        } else {
            self.team_ui.focus_previous()
        };
        if !changed {
            return;
        }
        self.load_focused_team_timeline();
        if let Some(label) = self.team_ui.focused_label() {
            self.push_event(format!("focused {label}"));
        }
        self.timeline.focus_composer();
    }

    pub(in crate::app) fn flush_streaming_animation_for_thread(&mut self, thread_id: &str) {
        if let Some(timeline) = self.team_timeline_for_thread_mut(thread_id) {
            timeline.flush_streaming_animation();
        } else {
            self.timeline.flush_streaming_animation();
        }
    }

    /// Recover the UI when a turn appears stuck because its completion event was
    /// dropped by a broadcast-channel overflow. Only fires when a `Lagged` was
    /// actually observed during the active turn and no event has arrived for
    /// [`STUCK_TURN_RECOVERY_TIMEOUT`], so it cannot clobber a normal turn that
    /// is simply quiet for a while. This only resets local UI state; it does not
    /// interrupt the backend turn, which may still be running.
    pub(in crate::app) fn recover_stuck_turn_if_needed(&mut self, now: Instant) {
        if self.active_turn_id.is_none() || !self.lagged_during_active_turn {
            return;
        }
        if now.saturating_duration_since(self.last_event_at) < STUCK_TURN_RECOVERY_TIMEOUT {
            return;
        }
        let thread_id = self.focused_thread_id().to_string();
        self.flush_streaming_animation_for_thread(&thread_id);
        self.active_turn_id = None;
        self.lagged_during_active_turn = false;
        self.active_turn_timer.reset();
        self.progress.set(TerminalProgress::Idle);
        self.current_turn_input_tokens = 0;
        self.current_turn_output_tokens = 0;
        self.current_turn_reasoning_tokens = None;
        self.current_turn_total_tokens = 0;
        self.clear_compaction_progress();
        self.working_status_override = None;
        self.timeline.push_system(
            "recovered UI after a dropped turn-completion event (the backend turn may still be running)"
                .to_string(),
        );
    }

    pub(in crate::app) fn tick_streaming_animations(&mut self, now: Instant, width: u16) -> bool {
        let mut changed = self.timeline.tick_streaming_animation(now, width);
        for timeline in self.team_timelines.values_mut() {
            changed |= timeline.tick_streaming_animation(now, width);
        }
        changed
    }

    pub(in crate::app) fn update_working_status_from_reasoning(&mut self, delta: &str) {
        if let Some(heading) = reasoning_heading_from_delta(delta) {
            self.working_status_override = Some(heading);
        }
    }

    pub(in crate::app) fn has_streaming_animation(&self) -> bool {
        self.timeline.has_streaming_animation()
            || self.agent_activity.has_visible_animation()
            || self
                .team_timelines
                .values()
                .any(TimelineState::has_streaming_animation)
    }

    /// Whether the UI has anything live that requires continuous repainting:
    /// an active turn (working spinner + elapsed timer), a streaming
    /// reveal/sheen animation, the welcome animation, or in-flight voice
    /// capture/transcription.
    pub(in crate::app) fn is_ui_live(&self) -> bool {
        self.active_turn_id.is_some()
            || self.has_streaming_animation()
            || self.voice.is_busy()
            || (self.show_welcome() && self.welcome.is_animating(self.animation_frame))
    }

    pub(in crate::app) fn show_welcome(&self) -> bool {
        self.roadmap_mode.is_none()
            && self.focused_thread_id() == self.thread_id
            && self.thread_message_count == 0
            && self.timeline.is_empty()
            && self.active_turn_id.is_none()
            && self.pending_turn_requests.is_empty()
            && self.queued_prompt_count() == 0
            && !self.voice.is_busy()
            && self.image_attachments.is_empty()
            && self.composer.lines().iter().all(String::is_empty)
    }

    pub(in crate::app) fn animation_poll_timeout(
        &self,
        next_tick: Instant,
        now: Instant,
    ) -> Duration {
        if self.has_streaming_animation() {
            stream_animation::STREAM_ANIMATION_FRAME_TIME
                .min(top_status_animation_poll_timeout(next_tick, now))
        } else {
            top_status_animation_poll_timeout(next_tick, now)
        }
    }

    pub(in crate::app) fn save_focused_team_timeline(&mut self) {
        let Some(member_id) = self.team_ui.focused_member_id() else {
            return;
        };
        self.team_timelines
            .insert(member_id.to_string(), std::mem::take(&mut self.timeline));
    }

    pub(in crate::app) fn load_focused_team_timeline(&mut self) {
        let Some(member_id) = self.team_ui.focused_member_id() else {
            return;
        };
        self.timeline = self
            .team_timelines
            .remove(member_id)
            .unwrap_or_else(|| TimelineState::new(self.scroll_settings, self.timeline_settings));
        self.timeline.set_settings(self.timeline_settings);
    }

    pub(in crate::app) fn team_timeline_for_thread_mut(
        &mut self,
        thread_id: &str,
    ) -> Option<&mut TimelineState> {
        let member_id = self.team_ui.member_id_for_thread(thread_id)?.to_string();
        if Some(member_id.as_str()) == self.team_ui.focused_member_id() {
            return Some(&mut self.timeline);
        }
        Some(
            self.team_timelines.entry(member_id).or_insert_with(|| {
                TimelineState::new(self.scroll_settings, self.timeline_settings)
            }),
        )
    }
}
