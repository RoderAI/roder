#[cfg(target_os = "macos")]
mod microphone;
mod recorder;
mod session;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use base64::Engine;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use roder_app_client::AppClient;
use roder_protocol::{
    JsonRpcRequest, SpeechAudioPayload, SpeechTranscribeParams, SpeechTranscribeResult,
};
use tokio::task::JoinHandle;

use super::{NativeDictation, TuiApp, composer_text, composer_textarea, decode_response};

const RECORD_COMMAND_ENV: &str = "RODER_VOICE_RECORD_COMMAND";
const PROVIDER_ENV: &str = "RODER_VOICE_PROVIDER";
const MODEL_ENV: &str = "RODER_VOICE_MODEL";
const LANGUAGE_ENV: &str = "RODER_VOICE_LANGUAGE";
const MIME_TYPE_ENV: &str = "RODER_VOICE_MIME_TYPE";
const HOLD_IDLE_STOP_ENV: &str = "RODER_VOICE_HOLD_IDLE_STOP_MS";
const DEFAULT_MIME_TYPE: &str = "audio/wav";
const DEFAULT_HOLD_IDLE_STOP: Duration = Duration::from_millis(2_000);
const MANUAL_STOP_KEY_GAP: Duration = Duration::from_millis(1_200);
const RECORDING_FINISH_TIMEOUT: Duration = Duration::from_secs(10);
const RECORDER_INTERRUPT_TIMEOUT: Duration = Duration::from_secs(3);
const RECORDER_TERMINATE_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::app) enum VoiceMode {
    Hold,
    Tap,
}

#[derive(Debug)]
pub(in crate::app) struct VoiceState {
    enabled: bool,
    mode: VoiceMode,
    record_command: Option<String>,
    provider: Option<String>,
    model: Option<String>,
    language: Option<String>,
    mime_type: String,
    hold_idle_stop: Duration,
    recording: Option<VoiceRecording>,
    transcription_task: Option<JoinHandle<anyhow::Result<String>>>,
    unavailable_reported: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VoiceTrigger {
    Keyboard,
    Button,
}

#[derive(Debug)]
struct VoiceRecording {
    process: Recorder,
    trigger: VoiceTrigger,
    started_at: Instant,
    last_space_at: Instant,
    refreshed_by_hold: bool,
}

#[derive(Debug, Clone, Default)]
pub(in crate::app) struct VoiceConfig {
    pub(in crate::app) enabled: Option<bool>,
    pub(in crate::app) mode: Option<VoiceMode>,
    pub(in crate::app) record_command: Option<String>,
    pub(in crate::app) provider: Option<String>,
    pub(in crate::app) model: Option<String>,
    pub(in crate::app) language: Option<String>,
    pub(in crate::app) mime_type: Option<String>,
    pub(in crate::app) hold_idle_stop_millis: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VoiceKeyAction {
    Pass,
    Consumed,
    Start,
    Stop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VoiceCommandAction {
    Toggle,
    Enable(VoiceMode),
    Disable,
    Status,
}

impl Default for VoiceState {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: VoiceMode::Hold,
            record_command: None,
            provider: None,
            model: None,
            language: None,
            mime_type: DEFAULT_MIME_TYPE.to_string(),
            hold_idle_stop: DEFAULT_HOLD_IDLE_STOP,
            recording: None,
            transcription_task: None,
            unavailable_reported: false,
        }
    }
}

impl VoiceState {
    pub(in crate::app) fn dictation(&self) -> NativeDictation {
        if self.is_transcribing() {
            NativeDictation::Transcribing
        } else if self.recording.is_some() {
            NativeDictation::Recording
        } else {
            NativeDictation::Idle
        }
    }

    pub(in crate::app) fn cancel(&mut self) {
        // The recorder subprocess has kill_on_drop enabled.
        self.recording.take();
        if let Some(task) = self.transcription_task.take() {
            task.abort();
        }
    }

    pub(in crate::app) fn from_config(config: VoiceConfig) -> Self {
        Self {
            enabled: config.enabled.unwrap_or(false),
            mode: config.mode.unwrap_or(VoiceMode::Hold),
            record_command: non_empty_env(RECORD_COMMAND_ENV).or(config.record_command),
            provider: non_empty_env(PROVIDER_ENV).or(config.provider),
            model: non_empty_env(MODEL_ENV).or(config.model),
            language: non_empty_env(LANGUAGE_ENV).or(config.language),
            mime_type: non_empty_env(MIME_TYPE_ENV)
                .or(config.mime_type)
                .unwrap_or_else(|| DEFAULT_MIME_TYPE.to_string()),
            hold_idle_stop: voice_duration_from_env(HOLD_IDLE_STOP_ENV)
                .or_else(|| config.hold_idle_stop_millis.map(Duration::from_millis))
                .unwrap_or(DEFAULT_HOLD_IDLE_STOP),
            ..Self::default()
        }
    }

    pub(in crate::app) fn footer_hint(&self, composer_is_empty: bool) -> Option<String> {
        if !self.enabled {
            return None;
        }
        if self.recording.is_some() {
            return Some("  voice:recording".to_string());
        }
        if self.is_transcribing() {
            return Some("  voice:transcribing".to_string());
        }
        if !composer_is_empty {
            return None;
        }
        Some(match self.mode {
            VoiceMode::Hold => "  hold Space to speak".to_string(),
            VoiceMode::Tap => "  tap Space to speak".to_string(),
        })
    }

    #[cfg(test)]
    pub(in crate::app) fn enable_for_test(&mut self) {
        self.enabled = true;
    }

    fn handle_key(&self, key: KeyEvent, composer_is_blank: bool) -> VoiceKeyAction {
        if !self.enabled || key.modifiers != KeyModifiers::NONE || key.code != KeyCode::Char(' ') {
            return VoiceKeyAction::Pass;
        }
        if self
            .recording
            .as_ref()
            .is_some_and(|r| r.trigger == VoiceTrigger::Button)
        {
            return VoiceKeyAction::Pass;
        }
        if self.is_transcribing() {
            return VoiceKeyAction::Consumed;
        }

        match self.mode {
            VoiceMode::Hold => match key.kind {
                KeyEventKind::Press if self.should_stop_hold_recording_with_space() => {
                    VoiceKeyAction::Stop
                }
                KeyEventKind::Press | KeyEventKind::Repeat if self.recording.is_some() => {
                    VoiceKeyAction::Consumed
                }
                KeyEventKind::Press | KeyEventKind::Repeat if composer_is_blank => {
                    VoiceKeyAction::Start
                }
                KeyEventKind::Release if self.recording.is_some() => VoiceKeyAction::Stop,
                _ => VoiceKeyAction::Pass,
            },
            VoiceMode::Tap => match key.kind {
                KeyEventKind::Press | KeyEventKind::Repeat if self.recording.is_some() => {
                    VoiceKeyAction::Stop
                }
                KeyEventKind::Press | KeyEventKind::Repeat if composer_is_blank => {
                    VoiceKeyAction::Start
                }
                KeyEventKind::Release if self.recording.is_some() => VoiceKeyAction::Consumed,
                _ => VoiceKeyAction::Pass,
            },
        }
    }

    fn start_recording(&mut self, trigger: VoiceTrigger) -> VoiceStartResult {
        if self.recording.is_some() {
            return VoiceStartResult::AlreadyRecording;
        }
        match self.open_recorder(trigger) {
            Ok(process) => {
                self.unavailable_reported = false;
                self.recording = Some(VoiceRecording {
                    process,
                    trigger,
                    started_at: Instant::now(),
                    last_space_at: Instant::now(),
                    refreshed_by_hold: false,
                });
                VoiceStartResult::Started
            }
            Err(err) => self.unavailable_once(format!("failed to start voice recorder: {err}")),
        }
    }

    fn open_recorder(&self, _trigger: VoiceTrigger) -> anyhow::Result<Recorder> {
        #[cfg(target_os = "macos")]
        if _trigger == VoiceTrigger::Button && self.record_command.is_none() {
            return microphone::Microphone::start().map(Recorder::Native);
        }
        let command = self.record_command().ok_or_else(|| anyhow::anyhow!(
            "no recorder found; set [tui.voice].record_command in config.toml or {RECORD_COMMAND_ENV} to a command that records audio to stdout"
        ))?;
        spawn_recording_command(&command)
    }

    pub(in crate::app) fn recording_info(&self) -> Option<(u64, Option<[u8; 64]>)> {
        let recording = self.recording.as_ref()?;
        Some((
            recording.started_at.elapsed().as_secs(),
            recording.process.waveform(),
        ))
    }

    fn take_recording(&mut self) -> Option<VoiceRecording> {
        self.recording.take()
    }

    fn take_idle_hold_recording(&mut self, now: Instant) -> Option<VoiceRecording> {
        if !matches!(self.mode, VoiceMode::Hold) {
            return None;
        }
        let recording = self.recording.as_ref()?;
        if !recording.refreshed_by_hold {
            return None;
        }
        if now.duration_since(recording.last_space_at) < self.hold_idle_stop {
            return None;
        }
        self.recording.take()
    }

    fn command_status(&self) -> String {
        let state = if self.enabled { "enabled" } else { "disabled" };
        let command = self
            .record_command()
            .unwrap_or_else(|| "not configured".to_string());
        format!(
            "Voice mode {state} ({}). Recorder: {command}. Provider: {}. Model: {}. Language: {}.",
            self.mode.label(),
            self.provider.as_deref().unwrap_or("default"),
            self.model.as_deref().unwrap_or("default"),
            self.language.as_deref().unwrap_or("default"),
        )
    }

    fn record_command(&self) -> Option<String> {
        self.record_command.clone().or_else(auto_record_command)
    }

    pub(in crate::app) fn is_transcribing(&self) -> bool {
        self.transcription_task.is_some()
    }

    /// Whether voice capture or transcription is in flight. Used by the event
    /// loop to keep repainting (and polling at the animation cadence) while the
    /// voice indicator is animating.
    pub(in crate::app) fn is_busy(&self) -> bool {
        self.recording.is_some() || self.is_transcribing()
    }

    fn start_transcribing(&mut self, task: JoinHandle<anyhow::Result<String>>) {
        self.transcription_task = Some(task);
    }

    fn transcription_finished(&self) -> bool {
        self.transcription_task
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
    }

    fn take_transcription_task(&mut self) -> Option<JoinHandle<anyhow::Result<String>>> {
        self.transcription_task.take()
    }

    pub(in crate::app) fn provider(&self) -> Option<&str> {
        self.provider.as_deref()
    }

    pub(in crate::app) fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    fn note_space_event(&mut self) {
        if let Some(recording) = self.recording.as_mut() {
            recording.last_space_at = Instant::now();
            recording.refreshed_by_hold = true;
        }
    }

    fn should_stop_hold_recording_with_space(&self) -> bool {
        let Some(recording) = self.recording.as_ref() else {
            return false;
        };
        if recording.refreshed_by_hold {
            return false;
        }
        recording.last_space_at.elapsed() >= MANUAL_STOP_KEY_GAP
    }

    fn unavailable_once(&mut self, message: String) -> VoiceStartResult {
        if self.unavailable_reported {
            VoiceStartResult::UnavailableAlreadyReported
        } else {
            self.unavailable_reported = true;
            VoiceStartResult::Unavailable(message)
        }
    }
}

impl VoiceMode {
    fn label(self) -> &'static str {
        match self {
            Self::Hold => "hold",
            Self::Tap => "tap",
        }
    }

    pub(in crate::app) fn from_config_value(value: &str) -> Option<Self> {
        match value.trim() {
            "hold" => Some(Self::Hold),
            "tap" => Some(Self::Tap),
            _ => None,
        }
    }
}

impl VoiceCommandAction {
    fn parse(args: &str) -> Result<Self, String> {
        match args.trim() {
            "" => Ok(Self::Toggle),
            "hold" => Ok(Self::Enable(VoiceMode::Hold)),
            "tap" => Ok(Self::Enable(VoiceMode::Tap)),
            "off" | "disable" => Ok(Self::Disable),
            "status" => Ok(Self::Status),
            other => Err(format!(
                "Unknown /voice argument '{other}'. Use /voice, /voice hold, /voice tap, /voice off, or /voice status."
            )),
        }
    }
}

use recorder::{Recorder, auto_record_command, finish_recording, spawn_recording_command};
use session::*;
