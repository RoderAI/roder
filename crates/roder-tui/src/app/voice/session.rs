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

    pub(in crate::app) async fn handle_voice_key(&mut self, key: KeyEvent) -> bool {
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
                match self.voice.start_recording() {
                    VoiceStartResult::Started => {
                        self.push_event("voice recording started".to_string());
                    }
                    VoiceStartResult::AlreadyRecording => {}
                    VoiceStartResult::Unavailable(message) => {
                        self.record_error(format!("voice recording unavailable: {message}"));
                    }
                    VoiceStartResult::UnavailableAlreadyReported => {}
                }
                true
            }
            VoiceKeyAction::Stop => {
                if let Some(recording) = self.voice.take_recording() {
                    self.finish_voice_recording(recording).await;
                }
                true
            }
        }
    }

    pub(in crate::app) async fn stop_idle_voice_recording(&mut self, now: Instant) {
        if let Some(recording) = self.voice.take_idle_hold_recording(now) {
            self.finish_voice_recording(recording).await;
        }
    }

    pub(in crate::app) async fn finish_voice_transcription_if_ready(&mut self) {
        if !self.voice.transcription_finished() {
            return;
        }
        let Some(task) = self.voice.take_transcription_task() else {
            self.voice.finish_transcribing();
            return;
        };
        self.voice.finish_transcribing();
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

    async fn finish_voice_recording(&mut self, recording: VoiceRecording) {
        let elapsed = recording.started_at.elapsed();
        match tokio::time::timeout(RECORDING_FINISH_TIMEOUT, finish_recording(recording)).await {
            Err(_) => self.record_error("voice recording stop timed out".to_string()),
            Ok(Err(err)) => self.record_error(format!("voice recording failed: {err}")),
            Ok(Ok(audio)) if audio.is_empty() => {
                self.record_error("voice recording produced no audio".to_string());
            }
            Ok(Ok(audio)) => {
                self.push_event(format!(
                    "voice recording stopped after {:.1}s",
                    elapsed.as_secs_f32()
                ));
                self.start_voice_transcription(audio);
            }
        }
    }

    fn start_voice_transcription(&mut self, audio: Vec<u8>) {
        let client = self.client.clone();
        let provider = self.voice.provider.clone();
        let model = self.voice.model.clone();
        let mime_type = self.voice.mime_type.clone();
        let language = self.voice.language.clone();
        let task = tokio::spawn(async move {
            transcribe_voice_audio(client, provider, model, mime_type, language, audio).await
        });
        self.voice.start_transcribing(task);
        self.push_event("voice transcription started".to_string());
    }

    fn insert_voice_transcript(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            self.push_event("voice transcript was empty".to_string());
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

pub(in crate::app) fn auto_record_command() -> Option<String> {
    if command_exists("rec") {
        return Some("rec -q -t wav -".to_string());
    }
    if cfg!(target_os = "macos") && command_exists("ffmpeg") {
        return Some(
            "ffmpeg -hide_banner -loglevel error -f avfoundation -i ':0' -ac 1 -ar 16000 -f wav pipe:1"
                .to_string(),
        );
    }
    if cfg!(target_os = "linux") && command_exists("arecord") {
        return Some("arecord -q -f S16_LE -r 16000 -c 1 -t wav -".to_string());
    }
    None
}

fn command_exists(command: &str) -> bool {
    let path_var = std::env::var_os("PATH").unwrap_or_else(|| OsString::from(""));
    std::env::split_paths(&path_var).any(|dir| dir.join(command).is_file())
}

pub(in crate::app) fn spawn_recording_command(command: &str) -> anyhow::Result<Child> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let exec_command = format!("exec {command}");
    let child = Command::new(shell)
        .arg("-lc")
        .arg(exec_command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    Ok(child)
}

pub(in crate::app) async fn finish_recording(
    mut recording: VoiceRecording,
) -> anyhow::Result<Vec<u8>> {
    drop(recording.child.stdin.take());
    let mut stdout = recording
        .child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("recording command stdout unavailable"))?;
    let mut stderr = recording
        .child
        .stderr
        .take()
        .ok_or_else(|| anyhow::anyhow!("recording command stderr unavailable"))?;
    let stdout_task = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).await.map(|_| bytes)
    });
    let stderr_task = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).await.map(|_| bytes)
    });

    request_recorder_stop(&mut recording.child).await?;
    let status = wait_for_recorder_exit(&mut recording.child).await?;
    let stdout = read_pipe_task(stdout_task).await?;
    let stderr = read_pipe_task(stderr_task).await?;
    if stdout.is_empty() && !status.success() && !stderr.is_empty() {
        anyhow::bail!("{}", String::from_utf8_lossy(&stderr).trim());
    }
    Ok(stdout)
}

async fn request_recorder_stop(child: &mut Child) -> anyhow::Result<()> {
    if child.id().is_none() {
        return Ok(());
    }
    if let Err(err) = send_recorder_signal(child, "INT").await
        && child.try_wait()?.is_none()
    {
        return Err(err);
    }
    Ok(())
}

async fn wait_for_recorder_exit(child: &mut Child) -> anyhow::Result<std::process::ExitStatus> {
    match tokio::time::timeout(RECORDER_INTERRUPT_TIMEOUT, child.wait()).await {
        Ok(status) => return Ok(status?),
        Err(_) => {
            if let Err(err) = send_recorder_signal(child, "TERM").await
                && child.try_wait()?.is_none()
            {
                return Err(err);
            }
        }
    }
    match tokio::time::timeout(RECORDER_TERMINATE_TIMEOUT, child.wait()).await {
        Ok(status) => Ok(status?),
        Err(_) => {
            child.kill().await?;
            Ok(child.wait().await?)
        }
    }
}

async fn send_recorder_signal(child: &Child, signal: &str) -> anyhow::Result<()> {
    let Some(pid) = child.id() else {
        return Ok(());
    };
    #[cfg(unix)]
    {
        let status = Command::new("kill")
            .arg(format!("-{signal}"))
            .arg(pid.to_string())
            .status()
            .await?;
        if !status.success() {
            anyhow::bail!("failed to send SIG{signal} to recorder process {pid}");
        }
    }
    #[cfg(not(unix))]
    {
        let _ = signal;
        let _ = pid;
    }
    Ok(())
}

async fn read_pipe_task(
    task: tokio::task::JoinHandle<std::io::Result<Vec<u8>>>,
) -> anyhow::Result<Vec<u8>> {
    match tokio::time::timeout(Duration::from_secs(1), task).await {
        Ok(result) => Ok(result??),
        Err(_) => Ok(Vec::new()),
    }
}
