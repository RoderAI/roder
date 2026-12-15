use super::*;

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) async fn run_voice_slash_command(&mut self, args: &str) {
        let action = match VoiceCommandAction::parse(args) {
            Ok(action) => action,
            Err(message) => {
                self.timeline.push_error(message);
                return;
            }
        };

        match action {
            VoiceCommandAction::Toggle => {
                self.voice.enabled = !self.voice.enabled;
            }
            VoiceCommandAction::Enable(mode) => {
                self.voice.enabled = true;
                self.voice.mode = mode;
            }
            VoiceCommandAction::Disable => {
                self.voice.enabled = false;
            }
            VoiceCommandAction::Status => {}
        }

        if !matches!(action, VoiceCommandAction::Status)
            && let Err(err) = self.save_voice_config()
        {
            self.record_error(format!("failed to save voice config: {err}"));
        }
        if !matches!(action, VoiceCommandAction::Status) && !self.voice.enabled {
            self.voice.cancel();
        }

        let message = if matches!(action, VoiceCommandAction::Status) {
            self.voice.command_status()
        } else if self.voice.enabled {
            let recorder_hint = if self.voice.record_command().is_some() {
                String::new()
            } else {
                " Set [tui.voice].record_command to enable microphone capture.".to_string()
            };
            format!(
                "Voice mode enabled ({}). {} Space to record.{recorder_hint}",
                self.voice.mode.label(),
                match self.voice.mode {
                    VoiceMode::Hold => "Hold",
                    VoiceMode::Tap => "Tap",
                }
            )
        } else {
            "Voice mode disabled.".to_string()
        };
        self.timeline.push_system(message);
        self.push_event(format!("slash command: /voice {}", args.trim()));
    }

    pub(in crate::app) fn toggle_dictation(&mut self) {
        match self.voice.dictation() {
            NativeDictation::Transcribing => {}
            NativeDictation::Recording => self.stop_voice_recording(),
            NativeDictation::Idle => {
                // A click is explicit, so it can append to a draft even with
                // the optional Space shortcut disabled. Do not persist changes.
                self.voice.unavailable_reported = false;
                self.start_voice_recording(VoiceTrigger::Button);
            }
        }
    }

    fn start_voice_recording(&mut self, trigger: VoiceTrigger) {
        match self.voice.start_recording(trigger) {
            VoiceStartResult::Started => self.push_event("voice recording started".to_string()),
            VoiceStartResult::AlreadyRecording | VoiceStartResult::UnavailableAlreadyReported => {}
            VoiceStartResult::Unavailable(message) => {
                self.record_error(format!("voice recording unavailable: {message}"));
            }
        }
    }

    fn stop_voice_recording(&mut self) {
        if let Some(recording) = self.voice.take_recording() {
            self.finish_voice_recording(recording);
        }
    }

    pub(in crate::app) fn handle_voice_key(&mut self, key: KeyEvent) -> bool {
        let composer_is_blank = composer_text(&self.composer).trim().is_empty();
        match self.voice.handle_key(key, composer_is_blank) {
            VoiceKeyAction::Pass => false,
            VoiceKeyAction::Consumed => {
                self.voice.note_space_event();
                true
            }
            VoiceKeyAction::Start => {
                if composer_is_blank {
                    self.composer = composer_textarea(self.theme);
                }
                self.start_voice_recording(VoiceTrigger::Keyboard);
                true
            }
            VoiceKeyAction::Stop => {
                self.stop_voice_recording();
                true
            }
        }
    }

    pub(in crate::app) fn poll_voice_recording(&mut self, now: Instant) {
        if self
            .voice
            .recording
            .as_mut()
            .is_some_and(|r| r.process.failed())
        {
            self.stop_voice_recording();
        } else if let Some(recording) = self.voice.take_idle_hold_recording(now) {
            self.finish_voice_recording(recording);
        }
    }

    pub(in crate::app) async fn finish_voice_transcription_if_ready(&mut self) {
        if !self.voice.transcription_finished() {
            return;
        }
        let Some(task) = self.voice.take_transcription_task() else {
            return;
        };
        match task.await {
            Ok(Ok(text)) => self.insert_voice_transcript(&text),
            Ok(Err(err)) => self.record_error(format!("voice transcription failed: {err}")),
            Err(err) => self.record_error(format!("voice transcription task failed: {err}")),
        }
    }

    fn save_voice_config(&self) -> anyhow::Result<()> {
        super::super::save_tui_value(
            &["voice", "enabled"],
            toml::Value::Boolean(self.voice.enabled),
        )?;
        super::super::save_tui_value(
            &["voice", "mode"],
            toml::Value::String(self.voice.mode.label().to_string()),
        )?;
        Ok(())
    }

    pub(in crate::app) fn set_voice_model(&mut self, provider: String, model: String) {
        self.voice.provider = Some(provider.clone());
        self.voice.model = Some(model.clone());
        match self.save_voice_provider_model() {
            Ok(()) => {
                self.timeline
                    .push_system(format!("Voice model set to {provider}/{model}."));
                self.push_event(format!("voice model: {provider}/{model}"));
            }
            Err(err) => {
                self.record_error(format!("failed to save voice model: {err}"));
            }
        }
    }

    fn save_voice_provider_model(&self) -> anyhow::Result<()> {
        if let Some(provider) = self.voice.provider.as_deref() {
            super::super::save_tui_value(
                &["voice", "provider"],
                toml::Value::String(provider.to_string()),
            )?;
        }
        if let Some(model) = self.voice.model.as_deref() {
            super::super::save_tui_value(
                &["voice", "model"],
                toml::Value::String(model.to_string()),
            )?;
        }
        Ok(())
    }

    fn finish_voice_recording(&mut self, recording: VoiceRecording) {
        let client = self.client.clone();
        let provider = self.voice.provider.clone();
        let model = self.voice.model.clone();
        let mime_type = self.voice.mime_type.clone();
        #[cfg(target_os = "macos")]
        let mime_type = match &recording.process {
            Recorder::Native(_) => DEFAULT_MIME_TYPE.into(),
            Recorder::Command(_) => mime_type,
        };
        let language = self.voice.language.clone();
        self.push_event(format!(
            "voice recording stopped after {:.1}s",
            recording.started_at.elapsed().as_secs_f32()
        ));
        // Stopping a subprocess can take seconds. Keep the UI responsive, and
        // allow Escape or a tab change to cancel before sending the audio.
        let task = tokio::spawn(async move {
            let audio = tokio::time::timeout(
                RECORDING_FINISH_TIMEOUT,
                finish_recording(recording.process),
            )
            .await
            .map_err(|_| anyhow::anyhow!("voice recording stop timed out"))??;
            anyhow::ensure!(!audio.is_empty(), "voice recording produced no audio");
            transcribe_voice_audio(client, provider, model, mime_type, language, audio).await
        });
        self.voice.start_transcribing(task);
    }

    fn insert_voice_transcript(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            self.record_error("No speech detected. Try recording again.".to_string());
            return;
        }
        let current = composer_text(&self.composer);
        if !current.is_empty() && !current.ends_with(char::is_whitespace) {
            self.composer.insert_str(" ");
        }
        self.composer.insert_str(text);
        self.slash_command_selection = 0;
        self.timeline.focus_composer();
        self.push_event("voice transcript inserted".to_string());
    }
}

async fn transcribe_voice_audio<C>(
    client: C,
    provider: Option<String>,
    model: Option<String>,
    mime_type: String,
    language: Option<String>,
    audio: Vec<u8>,
) -> anyhow::Result<String>
where
    C: AppClient,
{
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "speech/transcribe".to_string(),
            params: Some(serde_json::to_value(SpeechTranscribeParams {
                provider,
                model,
                audio: SpeechAudioPayload {
                    bytes_base64: base64::engine::general_purpose::STANDARD.encode(audio),
                    mime_type,
                    filename: Some("voice.wav".to_string()),
                },
                language,
                prompt: Some("Transcribe coding dictation for a terminal composer.".to_string()),
                diarization: false,
                metadata: BTreeMap::new(),
            })?),
        })
        .await;
    let result: SpeechTranscribeResult = decode_response(res)?;
    Ok(result.text)
}

pub(in crate::app) enum VoiceStartResult {
    Started,
    AlreadyRecording,
    Unavailable(String),
    UnavailableAlreadyReported,
}

pub(in crate::app) fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(in crate::app) fn voice_duration_from_env(name: &str) -> Option<Duration> {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(Duration::from_millis)
}
