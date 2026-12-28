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

/// How long another process may hold a thread's drafts before we mention it.
const BUSY_NOTICE_DELAY: Duration = Duration::from_secs(3);

struct Storage {
    path: PathBuf,
    // A second terminal must not independently recover or overwrite this queue.
    lock: File,
}

impl Drop for Storage {
    fn drop(&mut self) {
        // Closing the file is not enough: a program being started right now has
        // a copy of it, which would keep the lock.
        let _ = self.lock.unlock();
    }
}

impl Storage {
    /// `None` while another process holds the lock. With `only_new`, also when
    /// an earlier draft or queue is saved.
    fn open(dir: &Path, id: &str, only_new: bool) -> anyhow::Result<Option<(Self, Snapshot)>> {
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
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(err)) => return Err(err.into()),
        }
        let storage = Self { path, lock };
        if only_new && storage.path.exists() {
            return Ok(None);
        }
        let snapshot = match File::open(&storage.path) {
            Ok(file) => serde_json::from_reader(std::io::BufReader::new(file))?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Snapshot::default(),
            Err(err) => return Err(err.into()),
        };
        Ok(Some((storage, snapshot)))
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
    /// Set while another process holds the lock, until we get it.
    busy_since: Option<Instant>,
    busy_notice_shown: bool,
    /// An error to show once the thread is on screen.
    failure: Option<String>,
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

    /// Whether the next prompt was recovered and not confirmed yet.
    pub(super) fn queue_paused(&self) -> bool {
        self.drafts
            .slots
            .get(self.focused_thread_id())
            .is_some_and(|slot| {
                self.visible_queued_prompts()
                    .next()
                    .is_some_and(|(_, next)| slot.recovered.contains(&next.client_id))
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
            self.drafts.slots.insert(id.clone(), Slot::default());
            self.open_draft_storage(false);
        }
        self.restore_draft();
    }

    /// Take over the saved draft and queue of the current thread, unless another
    /// process still has them.
    fn open_draft_storage(&mut self, only_new: bool) -> bool {
        let id = self.drafts.current.clone();
        let opened = Storage::open(self.drafts.dir.as_ref().unwrap(), &id, only_new);
        let slot = self.drafts.slots.entry(id.clone()).or_default();
        match opened {
            Ok(Some((storage, mut snapshot))) => {
                for prompt in &mut snapshot.queue {
                    prompt.renew_client_id();
                    prompt.thread_id = Some(id.clone());
                    slot.recovered.insert(prompt.client_id);
                    self.queued_prompts.push(prompt.clone());
                }
                slot.snapshot = snapshot;
                slot.storage = Some(storage);
                slot.busy_since = None;
                true
            }
            Ok(None) => {
                slot.busy_since.get_or_insert_with(Instant::now);
                false
            }
            Err(err) => {
                slot.busy_since = None;
                slot.failure = Some(format!(
                    "Drafts and queued prompts can't be saved for this thread: {err}"
                ));
                false
            }
        }
    }

    /// Returns true if there is something new to show.
    fn retry_draft_storage(&mut self) -> bool {
        let Some(slot) = self.drafts.slots.get_mut(&self.drafts.current) else {
            return false;
        };
        if let Some(failure) = slot.failure.take() {
            self.record_error(failure);
            return true;
        }
        let Some(since) = slot.busy_since else {
            return false;
        };
        let notify = !slot.busy_notice_shown && since.elapsed() >= BUSY_NOTICE_DELAY;
        slot.busy_notice_shown |= notify;
        // An earlier draft must not replace what is being typed, or be
        // overwritten by it. Leave it until this prompt is sent or cleared.
        if self.open_draft_storage(self.has_prepared_prompt()) {
            self.restore_draft();
            return true;
        }
        if notify {
            self.timeline.push_terminal_notice(
                "This thread is open in another Roder. Your draft and queued prompts here are \
                 not saved until that one closes.",
            );
        }
        notify
    }

    fn restore_draft(&mut self) {
        let snapshot = &self.drafts.slots[&self.drafts.current].snapshot;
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

    /// Returns true if recovering an earlier draft changed what is on screen.
    pub(super) fn save_draft(&mut self, force: bool) -> bool {
        if !self.drafts.enabled() {
            return false;
        }
        self.sync_draft_focus();
        let now = Instant::now();
        if !force && self.drafts.next_check.is_some_and(|at| now < at) {
            return false;
        }
        self.drafts.next_check = Some(now + Duration::from_millis(250));
        let changed = self.retry_draft_storage();
        self.save_current_draft();
        changed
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
    use crate::app::tests::{rendered_timeline_text, test_app};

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
        for code in [KeyCode::Up, KeyCode::Up] {
            assert!(app.handle_queue_reorder_key(KeyEvent::new(code, KeyModifiers::ALT)));
        }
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

    #[cfg(unix)]
    #[tokio::test]
    async fn closing_frees_the_queue_even_if_a_child_process_inherited_its_lock() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        app.queue_prepared_prompt(PendingPrompt::with_images("a", "a", vec![]));
        app.save_draft(true);
        // What a program started at this moment holds until it is running.
        let storage = app.drafts.slots["thread-test"].storage.as_ref().unwrap();
        let _inherited = storage.lock.try_clone().unwrap();
        drop(app);

        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        assert_eq!(app.queued_prompt_count(), 1);
    }

    #[tokio::test]
    async fn a_second_window_recovers_the_queue_once_the_first_one_closes() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = test_app();
        first.enable_drafts(dir.path().into());
        first.queue_prepared_prompt(PendingPrompt::with_images("a", "a", vec![]));
        first.composer.insert_str("unfinished");
        first.save_draft(true);

        let mut second = test_app();
        second.enable_drafts(dir.path().into());
        second.queue_prepared_prompt(PendingPrompt::with_images("mine", "mine", vec![]));
        second.composer.insert_str("typing");
        assert!(!second.save_draft(true), "the first window is still open");
        let notice = |app: &mut TuiApp<LocalAppClient>| {
            rendered_timeline_text(app).contains("open in another Roder")
        };
        assert!(!notice(&mut second), "it may be about to close");
        let slot = second.drafts.slots.get_mut("thread-test").unwrap();
        slot.busy_since = Some(Instant::now() - BUSY_NOTICE_DELAY);
        assert!(second.save_draft(true));
        assert!(notice(&mut second));
        assert!(!second.save_draft(true), "said once");

        drop(first);
        second.save_draft(true);
        assert_eq!(second.queued_prompt_count(), 1);
        assert_eq!(composer_text(&second.composer), "typing");
        second.clear_prepared_prompt();
        assert!(second.save_draft(true));
        assert_eq!(second.queued_prompt_count(), 2);
        assert_eq!(composer_text(&second.composer), "unfinished");
        second.clear_prepared_prompt();

        // Its own prompt still runs. The recovered one waits for a yes.
        assert!(!second.queue_paused());
        assert!(second.submit_next_queued_prompt().await);
        assert_eq!(second.pending_turn_requests[0].prompt.message, "mine");
        assert!(second.queue_paused());
        assert!(!second.submit_next_queued_prompt().await);
        second.save_draft(true);
        drop(second);

        let mut third = test_app();
        third.enable_drafts(dir.path().into());
        assert_eq!(third.queued_prompt_count(), 1);
    }

    #[tokio::test]
    async fn typing_is_saved_as_soon_as_the_other_window_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = test_app();
        first.enable_drafts(dir.path().into());
        let mut second = test_app();
        second.enable_drafts(dir.path().into());
        second.composer.insert_str("typing");
        drop(first);
        second.save_draft(true);
        drop(second);
        let mut third = test_app();
        third.enable_drafts(dir.path().into());
        assert_eq!(composer_text(&third.composer), "typing");
    }

    #[tokio::test]
    async fn an_unreadable_file_is_reported_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        app.composer.insert_str("text");
        app.save_draft(true);
        let path = app.drafts.slots["thread-test"]
            .storage
            .as_ref()
            .unwrap()
            .path
            .clone();
        drop(app);
        fs::write(&path, "damaged").unwrap();
        let mut app = test_app();
        app.enable_drafts(dir.path().into());
        assert!(app.save_draft(true));
        assert!(rendered_timeline_text(&mut app).contains("can't be saved for this thread"));
        app.composer.insert_str("new");
        assert!(!app.save_draft(true), "said once");
        assert_eq!(fs::read_to_string(path).unwrap(), "damaged");
    }
}
