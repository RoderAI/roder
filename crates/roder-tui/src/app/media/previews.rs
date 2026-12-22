//! Image-owned layout, asynchronous preparation, and clipped rendering.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};

use ratatui::{
    Frame,
    layout::{Rect, Size},
    text::{Line, Span},
};
use ratatui_image::sliced::SignedPosition;

use crate::app::mouse_layer::MouseLayer;

use super::{
    super::Theme,
    image::{self, LoadedImage, TerminalImages},
    video::{self, Video},
};

#[cfg(test)]
#[path = "preview_worker_tests.rs"]
mod worker_tests;

#[path = "preview_suspension.rs"]
mod suspension;

#[path = "preview_controls.rs"]
mod controls;
pub(in crate::app) use controls::ImageAction;
use controls::{Controls, Preview};

const MAX_PREVIEWS: usize = 32;
const MAX_PER_ITEM: usize = 4;
const WORK_QUEUE: usize = 4;

struct Entry {
    id: u64,
    path: PathBuf,
    width: u16,
    pending: bool,
    image: Option<LoadedImage>,
    /// Rows stay reserved while pixels are rebuilt so the transcript does not jump.
    size: Option<Size>,
    error: Option<String>,
    video: Option<Video>,
}

impl Entry {
    fn controls(&self, terminal: Option<TerminalImages>) -> Controls {
        match (&self.video, terminal) {
            (None, _) => Controls::Image,
            (Some(_), Some(terminal)) if video::can_play(terminal) => Controls::Video,
            (Some(_), _) => Controls::Poster,
        }
    }

    fn rows(&self) -> usize {
        // The path label, then the image and its controls.
        1 + self
            .size
            .map_or(0, |size| usize::from(size.height + controls::ROWS))
    }

    fn set_image(&mut self, image: LoadedImage) {
        self.size = Some(image.size);
        self.image = Some(image);
        self.error = None;
    }

    fn set_error(&mut self, error: String) {
        self.image = None;
        self.size = None;
        self.error = Some(error);
    }
}

struct Job {
    id: u64,
    path: PathBuf,
    width: u16,
    terminal: TerminalImages,
}

struct Completion {
    id: u64,
    width: u16,
    image: Result<LoadedImage, String>,
}

struct Worker {
    jobs: SyncSender<Job>,
    results: Receiver<Completion>,
}

impl Worker {
    fn new() -> std::io::Result<Self> {
        let (jobs, receiver) = mpsc::sync_channel::<Job>(WORK_QUEUE);
        let (sender, results) = mpsc::sync_channel(WORK_QUEUE);
        std::thread::Builder::new()
            .name("transcript-images".into())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    let image = image::load(&job.path, job.width, job.terminal);
                    if sender
                        .send(Completion {
                            id: job.id,
                            width: job.width,
                            image,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self { jobs, results })
    }
}

pub(in crate::app) struct ImagePreviews {
    entries: BTreeMap<usize, Vec<Entry>>,
    terminal: Option<TerminalImages>,
    worker: Option<Worker>,
    next_id: u64,
    visible: bool,
    last_frame: Size,
    last_sixel_areas: RefCell<Vec<Rect>>,
}

impl std::fmt::Debug for ImagePreviews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagePreviews")
            .field("items", &self.entries.len())
            .field("terminal", &self.terminal)
            .finish_non_exhaustive()
    }
}

impl Default for ImagePreviews {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            terminal: TerminalImages::detect(),
            worker: None,
            next_id: 0,
            visible: true,
            last_frame: Size::ZERO,
            last_sixel_areas: RefCell::new(Vec::new()),
        }
    }
}

impl ImagePreviews {
    pub(in crate::app) fn paths(&self, item: usize) -> Vec<PathBuf> {
        self.entries
            .get(&item)
            .into_iter()
            .flatten()
            .map(|e| e.path.clone())
            .collect()
    }
    pub fn has(&self, item: usize) -> bool {
        self.entries.contains_key(&item)
    }

    pub fn attach(&mut self, item: usize, paths: impl IntoIterator<Item = PathBuf>) {
        let paths = paths.into_iter().take(MAX_PER_ITEM).collect::<Vec<_>>();
        if paths.is_empty() {
            return;
        }
        let entries = self.entries.entry(item).or_default();
        for path in paths {
            if entries.len() >= MAX_PER_ITEM {
                break;
            }
            if entries.iter().any(|entry| entry.path == path) {
                continue;
            }
            self.next_id += 1;
            entries.push(Entry {
                id: self.next_id,
                video: video::is_playable(&path).then(Video::new),
                path,
                width: 0,
                pending: false,
                image: None,
                size: None,
                error: self
                    .terminal
                    .is_none()
                    .then(|| "open file to view; terminal preview unavailable".into()),
            });
        }
        while self.entries.values().map(Vec::len).sum::<usize>() > MAX_PREVIEWS {
            self.entries.pop_first();
        }
    }

    /// Called from the update loop, never from rendering. File I/O, decoding, resizing and
    /// protocol encoding happen on one worker with bounded job/result queues.
    pub fn update(&mut self, frame: Size) -> bool {
        let width = frame.width;
        let mut changed = false;
        if self.last_frame != frame {
            // Resizing clears the screen, and terminals can drop image data with it. A width
            // change already reloads every image; a height change needs the same treatment.
            self.last_frame = frame;
            changed = self.discard_pixels();
        }
        let mut disconnected = false;
        if let Some(worker) = &self.worker {
            loop {
                let completion = match worker.results.try_recv() {
                    Ok(completion) => completion,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                };
                if let Some(entry) = self
                    .entries
                    .values_mut()
                    .flatten()
                    .find(|entry| entry.id == completion.id)
                {
                    entry.pending = false;
                    if completion.width == width {
                        // A discard can happen while this job was queued. Its protocol was
                        // never transmitted, so it is still current.
                        entry.width = width;
                        match completion.image {
                            Ok(image) => {
                                if let (Some(video), Some(terminal)) =
                                    (&mut entry.video, self.terminal)
                                {
                                    video.poster_loaded(
                                        &entry.path,
                                        &image,
                                        terminal,
                                        Instant::now(),
                                    );
                                }
                                entry.set_image(image);
                            }
                            Err(error) => entry.set_error(error),
                        }
                        changed = true;
                    }
                }
            }
        }
        if disconnected {
            for entry in self.entries.values_mut().flatten() {
                entry.pending = false;
                entry.set_error("preview worker stopped; open file to view".into());
            }
            self.worker = None;
            self.terminal = None;
            return true;
        }
        let needs_work = |entry: &Entry| !entry.pending && entry.width != width;
        if let Some(terminal) = &mut self.terminal
            && self.entries.values().flatten().any(needs_work)
        {
            terminal.remeasure();
        }
        let Some(terminal) = self.terminal else {
            return changed;
        };
        if !self.visible || width < 3 || self.entries.is_empty() {
            return changed;
        }
        if self.worker.is_none() {
            match Worker::new() {
                Ok(worker) => self.worker = Some(worker),
                Err(_) => {
                    for entry in self.entries.values_mut().flatten() {
                        entry.set_error("preview worker unavailable; open file to view".into());
                    }
                    self.terminal = None;
                    return true;
                }
            }
        }
        let Some(worker) = self.worker.as_ref() else {
            return changed;
        };
        for entry in self.entries.values_mut().flatten() {
            if !needs_work(entry) {
                continue;
            }
            let job = Job {
                id: entry.id,
                path: entry.path.clone(),
                width,
                terminal,
            };
            if worker.jobs.try_send(job).is_err() {
                break;
            }
            // Do not paint an old wider image while preparing a smaller terminal layout.
            if entry.image.take().is_some() {
                changed = true;
            }
            entry.width = width;
            entry.pending = true;
            entry.error = None;
        }
        changed
    }

    fn videos(&self) -> impl Iterator<Item = &Video> {
        self.entries
            .values()
            .flatten()
            .filter_map(|entry| entry.video.as_ref())
    }

    /// Show the next frame of a playing video. Rows never change, so unlike [`Self::update`]
    /// this needs a redraw but not a new layout.
    pub fn advance_videos(&mut self, now: Instant) -> bool {
        self.visible
            && self
                .entries
                .values_mut()
                .flatten()
                .filter_map(|entry| entry.video.as_mut())
                .fold(false, |changed, video| video.advance(now) | changed)
    }

    pub fn next_video_frame_in(&self, now: Instant) -> Option<Duration> {
        self.visible
            .then(|| {
                self.videos()
                    .filter_map(|video| video.next_frame_in(now))
                    .min()
            })
            .flatten()
    }

    /// The ID of an item's first playable video.
    pub fn video_id(&self, item: usize) -> Option<u64> {
        self.terminal
            .filter(|terminal| video::can_play(*terminal))?;
        self.entries
            .get(&item)?
            .iter()
            .find(|entry| entry.video.is_some() && entry.size.is_some())
            .map(|entry| entry.id)
    }

    pub fn has_video(&self, item: usize) -> bool {
        self.entries
            .get(&item)
            .is_some_and(|entries| entries.iter().any(|entry| entry.video.is_some()))
    }

    /// Play or pause one video. Starting one pauses the others.
    pub fn toggle_video(&mut self, id: u64, now: Instant) {
        let Some(terminal) = self.terminal else {
            return;
        };
        for entry in self.entries.values_mut().flatten() {
            let (Some(video), Some(size)) = (&mut entry.video, entry.size) else {
                continue;
            };
            if entry.id == id && !video.playing() {
                video.play(&entry.path, size, terminal, now);
            } else {
                video.pause();
            }
        }
    }

    /// Forget pixels the terminal may no longer hold; the next update prepares them again.
    fn discard_pixels(&mut self) -> bool {
        let mut discarded = false;
        for entry in self.entries.values_mut().flatten() {
            discarded |= entry.image.take().is_some();
            if let Some(video) = &mut entry.video {
                discarded |= video.discard_pixels();
            }
            entry.width = 0;
        }
        discarded
    }

    pub fn prepend(&mut self, count: usize) {
        self.entries = std::mem::take(&mut self.entries)
            .into_iter()
            .map(|(index, entries)| (index + count, entries))
            .collect();
    }

    pub fn remove(&mut self, removed: usize) {
        self.entries.remove(&removed);
        self.entries = std::mem::take(&mut self.entries)
            .into_iter()
            .map(|(index, entries)| (if index > removed { index - 1 } else { index }, entries))
            .collect();
    }

    pub fn append_rows(
        &self,
        item: usize,
        theme: Theme,
        width: u16,
        lines: &mut Vec<Line<'static>>,
    ) {
        if let Some(entries) = self.entries.get(&item) {
            for entry in entries {
                let kind = if entry.video.is_some() {
                    "video"
                } else {
                    "image"
                };
                let status = match (&entry.error, entry.size) {
                    (Some(error), _) => format!("{kind} ({error}): "),
                    (None, None) => format!("{kind} (loading preview): "),
                    (None, Some(_)) => String::new(),
                };
                // File names are untrusted text; control characters cannot reach the terminal.
                let label: String = entry
                    .path
                    .to_string_lossy()
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                // `.timeline-image` inherits the transcript's semantic muted text style.
                let label = truncate_cells(&format!("  {status}{label}"), width);
                lines.push(Line::from(Span::styled(label, theme.muted())));
                if let Some(size) = entry.size {
                    lines.extend((1..size.height + controls::ROWS).map(|_| Line::raw("")));
                    lines.push(controls::line(entry.controls(self.terminal), width, theme));
                }
            }
        }
    }

    pub fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        scroll: usize,
        mouse: &mut MouseLayer,
        last_row_for_item: impl Fn(usize) -> Option<usize>,
    ) {
        self.last_sixel_areas.borrow_mut().clear();
        for video in self.videos() {
            video.set_on_screen(false);
        }
        if !self.visible {
            return;
        }
        for (item, entries) in &self.entries {
            let Some(last_row) = last_row_for_item(*item) else {
                continue;
            };
            let reserved_rows = entries.iter().map(Entry::rows).sum::<usize>();
            let mut row = last_row + 1 - reserved_rows;
            for entry in entries {
                row += 1; // The human-readable metadata label is not image-owned.
                let Some(size) = entry.size else {
                    continue;
                };
                let mut picture = None;
                let playing = entry.video.as_ref().and_then(Video::frame);
                if let Some(image) = playing.or(entry.image.as_ref()) {
                    let x = area.width.saturating_sub(image.size.width) / 2;
                    if let Some(position) =
                        visible_position(x, row, image.size.height, scroll, area.height)
                    {
                        if image.size.width <= area.width.saturating_sub(2) {
                            let y = position.y.max(0) as u16;
                            let skipped = position.y.min(0).unsigned_abs();
                            let height = image
                                .size
                                .height
                                .saturating_sub(skipped)
                                .min(area.height.saturating_sub(y));
                            let visible =
                                Rect::new(area.x + x, area.y + y, image.size.width, height);
                            if image.is_sixel() {
                                self.last_sixel_areas.borrow_mut().push(visible);
                            }
                            image.render(frame, area, position);
                            picture = Some(visible);
                        }
                    }
                }
                row += usize::from(size.height + controls::ROWS) - 1;
                let controls = entry.controls(self.terminal);
                if let Some(video) = &entry.video {
                    video.set_on_screen(picture.is_some());
                    if controls == Controls::Video {
                        controls::paint_playback(video, area, row, scroll, frame.buffer_mut());
                    }
                }
                Preview {
                    id: entry.id,
                    path: &entry.path,
                    controls,
                    picture,
                }
                .register(area, row, scroll, mouse);
                row += 1;
            }
        }
    }
}

fn visible_position(
    x: u16,
    row: usize,
    rows: u16,
    scroll: usize,
    height: u16,
) -> Option<SignedPosition> {
    let relative = row as i64 - scroll as i64;
    if relative < i64::from(height)
        && relative + i64::from(rows) > 0
        && relative + i64::from(rows) <= i64::from(i16::MAX)
    {
        Some(SignedPosition::from((
            i16::try_from(x).ok()?,
            i16::try_from(relative).ok()?,
        )))
    } else {
        None
    }
}

fn truncate_cells(text: &str, width: u16) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|character| {
            used += Span::raw(character.to_string()).width();
            used <= usize::from(width)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::mouse_layer::MouseAction;

    #[test]
    fn image_placements_clip_both_edges_of_the_transcript() {
        assert!(visible_position(2, 10, 5, 0, 10).is_none());
        assert!(visible_position(2, 0, 5, 5, 10).is_none());
        let clipped_top = visible_position(2, 0, 5, 3, 10).unwrap();
        assert_eq!(clipped_top.y, -3);
        assert_eq!(clipped_top.x, 2);
        assert_eq!(visible_position(2, 8, 5, 0, 10).unwrap().y, 8);
    }

    #[test]
    fn fallback_rows_are_sanitized_and_follow_item_indices() {
        let mut previews = ImagePreviews {
            terminal: None,
            ..ImagePreviews::default()
        };
        previews.attach(1, [PathBuf::from("/tmp/picture\x1b.png")]);
        previews.prepend(120);
        let mut lines = Vec::new();
        previews.append_rows(121, Theme::for_terminal(), 100, &mut lines);
        assert_eq!(lines.len(), 1);
        let text = lines[0].to_string();
        assert!(text.contains("open file to view"));
        assert!(!text.contains('\x1b'));
        previews.remove(0);
        assert!(previews.entries.contains_key(&120));
        previews.remove(120);
        assert!(previews.entries.is_empty());
    }

    #[test]
    fn preview_retention_is_bounded_and_duplicate_paths_are_not_reloaded() {
        let mut previews = ImagePreviews {
            terminal: None,
            ..ImagePreviews::default()
        };
        for index in 0..100 {
            previews.attach(index, [PathBuf::from("a.png"), PathBuf::from("a.png")]);
        }
        assert_eq!(
            previews.entries.values().map(Vec::len).sum::<usize>(),
            MAX_PREVIEWS
        );
    }

    #[test]
    fn long_and_wide_metadata_never_creates_unreserved_wrap_rows() {
        let mut previews = ImagePreviews {
            terminal: None,
            ..ImagePreviews::default()
        };
        previews.attach(
            0,
            [PathBuf::from(format!(
                "/tmp/{}.png",
                "\u{753b}".repeat(100)
            ))],
        );
        let mut lines = Vec::new();
        previews.append_rows(0, Theme::for_terminal(), 15, &mut lines);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].width() <= 15);
    }

    #[test]
    fn image_rows_do_not_enter_text_and_never_paint_outside_transcript() {
        use ratatui::{Terminal, backend::TestBackend, widgets::Paragraph};
        use ratatui_image::{FontSize, picker::ProtocolType};

        let path =
            std::env::temp_dir().join(format!("roder-preview-layout-{}.png", std::process::id()));
        ::image::RgbaImage::from_pixel(16, 128, ::image::Rgba([30, 40, 50, 255]))
            .save(&path)
            .unwrap();
        for protocol in [ProtocolType::Kitty, ProtocolType::Sixel] {
            let terminal_images = TerminalImages {
                protocol,
                cell: FontSize::new(8, 16),
                tmux: false,
            };
            let mut previews = ImagePreviews {
                terminal: Some(terminal_images),
                ..ImagePreviews::default()
            };
            previews.attach(0, [path.clone()]);
            previews.entries.get_mut(&0).unwrap()[0]
                .set_image(image::load(&path, 20, terminal_images).unwrap());
            let mut lines = Vec::new();
            previews.append_rows(0, Theme::for_terminal(), 20, &mut lines);
            assert_eq!(lines.len(), 11); // One label, eight image rows, a gap and the buttons.
            assert!(lines.iter().all(|line| !line.to_string().contains('\x1b')));
            assert!(lines[1..10].iter().all(|line| line.to_string().is_empty()));
            assert_eq!(lines[10].to_string().trim(), "Open      Copy");

            let mut mouse = MouseLayer::default();
            let mut terminal = Terminal::new(TestBackend::new(20, 8)).unwrap();
            terminal
                .draw(|frame| {
                    frame.render_widget(Paragraph::new("composer"), Rect::new(0, 5, 20, 1));
                    previews.render(frame, Rect::new(0, 0, 20, 5), 3, &mut mouse, |item| {
                        (item == 0).then_some(10)
                    });
                })
                .unwrap();
            // Only the part of the picture on screen opens it.
            let open = Some(MouseAction::Image(ImageAction::Open(path.clone())));
            let size = previews.entries[&0][0].size.unwrap();
            let x = (20 - size.width) / 2;
            assert_eq!(mouse.action_at(x, 0), open);
            assert_eq!(mouse.action_at(x + size.width - 1, 4), open);
            assert_eq!(mouse.action_at(x - 1, 0), None);
            assert_eq!(mouse.action_at(x + size.width, 0), None);
            assert_eq!(mouse.action_at(x, 5), None);
            let buffer = terminal.backend().buffer();
            assert_eq!(buffer[(0, 5)].symbol(), "c");
            for y in 5..8 {
                for x in 0..20 {
                    assert!(!buffer[(x, y)].symbol().contains('\x1b'));
                }
            }
            terminal
                .draw(|frame| {
                    frame.render_widget(Paragraph::new("composer"), Rect::new(0, 5, 20, 1));
                })
                .unwrap();
            assert!(
                terminal
                    .backend()
                    .buffer()
                    .content
                    .iter()
                    .all(|cell| !cell.symbol().contains('\x1b'))
            );
        }
        std::fs::remove_file(path).unwrap();
    }
}
