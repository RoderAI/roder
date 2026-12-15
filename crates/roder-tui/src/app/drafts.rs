//! Terminal-only drafts. Never persist an in-flight request or a daemon-owned queue.
use super::*;
use sha2::{Digest, Sha256};
use std::fs::{self, File};

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Snapshot {
    text: String,
    #[serde(default)]
    cursor: Option<(usize, usize)>,
    attachments: Vec<PromptAttachment>,
    queue: Vec<PendingPrompt>,
}

struct Storage {
    path: PathBuf,
    // A second terminal must not independently recover or overwrite this queue.
    _lock: File,
}

impl Storage {
    fn open(dir: &Path, id: &str) -> anyhow::Result<(Self, Snapshot)> {
        fs::create_dir_all(dir)?;
        let key =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(id.as_bytes()));
        let path = dir.join(format!("{key}.json"));
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join(format!("{key}.lock")))?;
        lock.try_lock()?;
        let snapshot = match File::open(&path) {
            Ok(file) => serde_json::from_reader(std::io::BufReader::new(file))?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Snapshot::default(),
            Err(err) => return Err(err.into()),
        };
        Ok((Self { path, _lock: lock }, snapshot))
    }

    fn save(&self, snapshot: &Snapshot) -> anyhow::Result<()> {
        if snapshot.text.is_empty() && snapshot.attachments.is_empty() && snapshot.queue.is_empty()
        {
            match fs::remove_file(&self.path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err.into()),
                _ => return Ok(()),
            }
        }
        // NamedTempFile creates private files (0600 on Unix); rename is atomic.
        let mut tmp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        {
            use std::io::Write;
            let mut out = std::io::BufWriter::new(&mut tmp);
            serde_json::to_writer(&mut out, snapshot)?;
            out.flush()?;
        }
        tmp.persist(&self.path)?;
        Ok(())
    }
}

#[derive(Default)]
struct Slot {
    storage: Option<Storage>,
    snapshot: Snapshot,
    recovered: HashSet<u64>,
}

#[derive(Default)]
pub(super) struct DraftStore {
    dir: Option<PathBuf>,
    current: String,
    slots: HashMap<String, Slot>,
    next_check: Option<Instant>,
}

impl DraftStore {
    pub(super) fn enabled(&self) -> bool {
        self.dir.is_some()
    }

    pub(super) fn paused(&self, thread: &str) -> bool {
        self.slots
            .get(thread)
            .is_some_and(|slot| !slot.recovered.is_empty())
    }
}

impl<C: AppClient> TuiApp<C> {
    pub(super) fn enable_drafts(&mut self, dir: PathBuf) {
        self.drafts.dir = Some(dir);
        self.sync_draft_focus();
    }

    pub(super) fn queue_paused(&self) -> bool {
        self.drafts
            .slots
            .get(self.focused_thread_id())
            .is_some_and(|slot| {
                !slot.recovered.is_empty()
                    && self
                        .visible_queued_prompts()
                        .any(|(_, p)| slot.recovered.contains(&p.client_id))
            })
    }

    pub(super) fn resume_local_queue(&mut self) {
        let id = self.focused_thread_id().to_owned();
        if let Some(slot) = self.drafts.slots.get_mut(&id) {
            slot.recovered.clear();
        }
    }

    pub(super) fn sync_draft_focus(&mut self) {
        if !self.drafts.enabled() || self.drafts.current == self.focused_thread_id() {
            return;
        }
        if !self.drafts.current.is_empty() {
            self.save_current_draft();
            self.clear_prepared_prompt();
        }
        let id = self.focused_thread_id().to_owned();
        self.drafts.current.clone_from(&id);
        if !self.drafts.slots.contains_key(&id) {
            let slot = match Storage::open(self.drafts.dir.as_ref().unwrap(), &id) {
                Ok((storage, mut snapshot)) => {
                    let mut recovered = HashSet::new();
                    for prompt in &mut snapshot.queue {
                        prompt.renew_client_id();
                        prompt.thread_id = Some(id.clone());
                        recovered.insert(prompt.client_id);
                        self.queued_prompts.push(prompt.clone());
                    }
                    Slot {
                        storage: Some(storage),
                        snapshot,
                        recovered,
                    }
                }
                Err(err) => {
                    self.push_event(format!("Draft autosave unavailable for this thread: {err}"));
                    Slot::default()
                }
            };
            self.drafts.slots.insert(id.clone(), slot);
        }
        let snapshot = &self.drafts.slots[&id].snapshot;
        if self.composer.is_empty() && self.image_attachments.is_empty() {
            self.composer.insert_str(&snapshot.text);
            if let Some((row, col)) = snapshot.cursor {
                self.composer.move_cursor(tui_textarea::CursorMove::Jump(
                    row.min(u16::MAX as usize) as u16,
                    col.min(u16::MAX as usize) as u16,
                ));
            }
            self.image_attachments.clone_from(&snapshot.attachments);
        }
    }

    pub(super) fn save_draft(&mut self, force: bool) {
        if !self.drafts.enabled() {
            return;
        }
        self.sync_draft_focus();
        let now = Instant::now();
        if !force && self.drafts.next_check.is_some_and(|at| now < at) {
            return;
        }
        self.drafts.next_check = Some(now + Duration::from_millis(250));
        self.save_current_draft();
    }

    fn save_current_draft(&mut self) {
        let id = &self.drafts.current;
        let Some(slot) = self.drafts.slots.get_mut(id) else {
            return;
        };
        let queue = self
            .queued_prompts
            .iter()
            .filter(|p| p.thread_id.as_ref().is_none_or(|t| t == id));
        let saved = &mut slot.snapshot;
        let cursor = (!self.composer.is_empty()).then(|| self.composer.cursor());
        if self
            .composer
            .lines()
            .iter()
            .map(String::as_str)
            .eq(saved.text.split('\n'))
            && saved.cursor == cursor
            && self.image_attachments == saved.attachments
            && queue.clone().eq(&saved.queue)
        {
            return;
        }
        saved.text = composer_text(&self.composer);
        saved.cursor = cursor;
        saved.attachments.clone_from(&self.image_attachments);
        saved.queue = queue.cloned().collect();
        slot.recovered
            .retain(|key| saved.queue.iter().any(|p| p.client_id == *key));
        if let Some(storage) = &slot.storage
            && let Err(err) = storage.save(saved)
        {
            self.push_event(format!("Could not save terminal draft: {err}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::test_app;

    fn image() -> InputImage {
        InputImage {
            image_url: "data:image/png;base64,YWJj".into(),
        }
    }

    #[test]
    fn switch_and_restart_restore_only_the_matching_thread() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        app.composer.insert_str("original\n  draft");
        app.composer
            .move_cursor(tui_textarea::CursorMove::Jump(0, 3));
        app.image_attachments
            .push(PromptAttachment::Inline(image()));
        app.thread_id = "../second".into();
        app.sync_draft_focus();
        assert!(!app.has_prepared_prompt());
        app.composer.insert_str("other");
        app.thread_id = "thread-test".into();
        app.sync_draft_focus();
        assert_eq!(composer_text(&app.composer), "original\n  draft");
        drop(app);

        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        assert_eq!(composer_text(&app.composer), "original\n  draft");
        assert_eq!(app.image_attachments, [PromptAttachment::Inline(image())]);
        assert_eq!(app.composer.cursor(), (0, 3));
        app.clear_prepared_prompt();
        app.save_draft(true);
        drop(app);
        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        assert!(!app.has_prepared_prompt());
    }

    #[tokio::test]
    async fn recovered_queue_requires_confirmation_and_does_not_replay_dispatched_items() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        app.queue_prepared_prompt(PendingPrompt::with_images("a", "a", vec![image()]));
        app.queue_prepared_prompt(PendingPrompt::with_images("b", "b", vec![]));
        assert!(app.rotate_queue(true));
        app.save_draft(true);
        let mut concurrent = test_app();
        concurrent.enable_drafts(dir.path().into());
        assert_eq!(concurrent.queued_prompt_count(), 0);
        drop(app);

        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        assert_eq!(app.queued_prompt_count(), 2);
        assert!(!app.submit_next_queued_prompt().await);
        app.submit_prompt().await;
        assert!(app.submit_next_queued_prompt().await);
        assert_eq!(app.pending_turn_requests[0].prompt.message, "b");
        drop(app);

        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        assert_eq!(app.queued_prompt_count(), 1);
        assert!(app.edit_latest_queued_prompt());
        assert_eq!(composer_text(&app.composer), "a");
        assert_eq!(app.image_attachments, [PromptAttachment::Inline(image())]);
        assert!(!app.queue_paused());
    }
}
