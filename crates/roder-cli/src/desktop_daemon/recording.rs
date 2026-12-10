//! A single ordered recording for every tab in a launched workspace.
use anyhow::Result;
use roder_api_transcript::{ApiTranscriptRecord, RecordedArtifactRef};
use roder_app_server::transcript::TranscriptRecorder;
use std::path::PathBuf;

#[derive(Clone)]
pub struct DesktopRecording {
    pub(super) recorder: TranscriptRecorder,
    frame_dir: Option<PathBuf>,
}

impl DesktopRecording {
    pub fn from_args(args: &[String]) -> Result<Option<Self>> {
        let options = crate::args::parse_cli_options(args)?;
        let Some(path) = options.record_api_transcript else {
            return Ok(None);
        };
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let frame_dir = if options.record_ui_frames {
            let dir = path.with_added_extension("frames");
            std::fs::create_dir_all(&dir)?;
            Some(dir)
        } else {
            None
        };
        let recorder = TranscriptRecorder::to_file(&path)?;
        crate::subcommands::tui_launch::push_transcript_header(&recorder, "gpui")?;
        Ok(Some(Self {
            recorder,
            frame_dir,
        }))
    }

    pub fn capture(&self, tab: usize, view: &roder_tui::NativeViewState) -> Result<()> {
        let Some(dir) = &self.frame_dir else {
            return Ok(());
        };
        let (seq, at_ms) = self.recorder.next_seq_at_ms();
        let path = dir.join(format!("{seq}-tab-{tab}.json"));
        let snapshot = serde_json::json!({
            "tab":tab, "thread":view.thread_id,"title":view.title,"model":view.model,"working":view.working,
            "messages":view.messages.iter().map(|m|serde_json::json!({"role":m.role,"text":m.text,"detail":m.detail})).collect::<Vec<_>>(),
            "composer":view.composer,"cursor":view.cursor,"queue":view.queued,
            "panel":view.panel.as_ref().map(|p|serde_json::json!({"title":p.title,"options":p.options.iter().map(|o|&o.label).collect::<Vec<_>>(),"selected":p.selected})),
            "palette":view.palette.as_ref().map(|p|serde_json::json!({"query":p.query,"selected":p.selected}))
        });
        let bytes = serde_json::to_vec(&snapshot)?;
        std::fs::write(&path, &bytes)?;
        self.recorder.push(ApiTranscriptRecord::Artifact {
            seq,
            at_ms,
            artifact: RecordedArtifactRef {
                path: path.to_string_lossy().into_owned(),
                media_type: "application/json".into(),
                sha256: None,
                bytes: Some(bytes.len() as u64),
            },
        })
    }
}
