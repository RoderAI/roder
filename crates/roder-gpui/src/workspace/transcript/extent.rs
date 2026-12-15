//! The list contains only the loaded suffix. Keep its anchor local and
//! translate the scrollbar in terms of distance from the end of the thread.
use super::*;
use crate::session::TranscriptSize;

#[derive(Default)]
pub(crate) struct Extent {
    total: Cell<usize>,
    loaded: Cell<usize>,
    older: Cell<bool>,
    saved: Cell<Option<TranscriptSize>>,
    estimate: Cell<Option<TranscriptSize>>,
    target: Cell<Option<f32>>,
    saving: Cell<bool>,
    upward: Cell<Option<std::time::Instant>>,
}

impl Extent {
    pub(super) fn update(&self, frame: &NativeViewState, saved: Option<TranscriptSize>) {
        self.total.set(frame.history_messages);
        self.loaded.set(frame.loaded_history_messages);
        self.older.set(frame.older_history);
        self.saved.set(saved);
    }

    pub fn pending(&self) -> Option<f32> {
        self.target.get()
    }

    pub fn cancel(&self) {
        self.target.set(None);
    }

    pub fn wheel(&self, distance: Pixels) {
        self.upward
            .set((distance < px(0.)).then(std::time::Instant::now));
    }

    pub(super) fn scrolling_back(&self) -> bool {
        self.upward
            .get()
            .is_some_and(|time| time.elapsed() < std::time::Duration::from_millis(300))
    }

    fn full_height(&self, width: u32, loaded_height: f32) -> f32 {
        let messages = self.total.get();
        let loaded = self.loaded.get();
        if !self.older.get() || messages <= loaded || width == 0 || loaded_height <= 0. {
            return loaded_height;
        }
        // Never extrapolate a tool-only page as one giant message. Freeze the
        // initial estimate across prepends instead of re-averaging each page.
        let matches =
            |s: &TranscriptSize| s.width == width && s.messages == messages && s.height > 0;
        let size = self
            .saved
            .get()
            .filter(matches)
            .or_else(|| self.estimate.get().filter(matches))
            .unwrap_or_else(|| {
                let average = (loaded_height / loaded.max(1) as f32).clamp(36., 500.);
                let height = loaded_height + average * (messages - loaded) as f32;
                TranscriptSize {
                    width,
                    height: height.round() as u32,
                    messages,
                    partial: true,
                }
            });
        self.estimate.set(Some(size));
        (size.height as f32).max(loaded_height + 1.)
    }

    pub fn max_offset(&self, list: &ListState) -> Pixels {
        let bounds = list.viewport_bounds().size;
        let loaded = list.max_offset_for_scrollbar().y;
        let height = self.full_height(
            f32::from(bounds.width).round() as u32,
            f32::from(loaded + bounds.height),
        );
        (px(height) - bounds.height).max(loaded)
    }

    pub fn scroll_to(&self, list: &ListState, position: f32) {
        let local = list.max_offset_for_scrollbar().y;
        let distance = self.max_offset(list) * (1. - position);
        if self.older.get() && (position == 0. || distance > local) {
            // Do not pin the viewport to each intermediate page boundary.
            self.target.set(Some(position));
            return;
        }
        self.cancel();
        list.set_offset_from_scrollbar(point(px(0.), -(local - distance).max(px(0.))));
    }
}

impl Workspace {
    // Coalesce layout changes. No session serialization inside a wheel event
    // or during list prepaint. Upgrade estimates when the final page arrives.
    pub(in crate::workspace) fn cache_transcript_size(&self, id: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let extent = tab.history.extent.clone();
        if extent.total.get() == 0 || extent.saving.get() {
            return;
        }
        let width = f32::from(tab.chat_scroll.viewport_bounds().size.width).round() as u32;
        if tab
            .saved
            .as_ref()
            .and_then(|s| s.transcript_size)
            .is_some_and(|s| {
                s.messages == extent.total.get()
                    && s.width == width
                    && (!s.partial || extent.older.get())
            })
        {
            return;
        }
        extent.saving.set(true);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            let _ = this.update(cx, |app, _| {
                extent.saving.set(false);
                let Some(tab) = app
                    .tabs
                    .iter_mut()
                    .find(|t| Rc::ptr_eq(&t.history.extent, &extent))
                else {
                    return;
                };
                let Some(saved) = &mut tab.saved else { return };
                let list = &tab.chat_scroll;
                let bounds = list.viewport_bounds().size;
                if extent.total.get() == 0
                    || bounds.width <= px(0.)
                    || list.max_offset_for_scrollbar().y <= px(0.)
                    || list.is_scrollbar_dragging()
                {
                    return;
                }
                saved.transcript_size = Some(TranscriptSize {
                    width: f32::from(bounds.width).round() as u32,
                    height: f32::from(bounds.height + extent.max_offset(list)).round() as u32,
                    messages: extent.total.get(),
                    partial: extent.older.get(),
                });
                app.persist();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Extent, TranscriptSize};

    #[test]
    fn restored_size_is_stable_across_pages_but_not_resize_or_replacement() {
        let extent = Extent::default();
        extent.older.set(true);
        extent.total.set(1000);
        extent.loaded.set(100);
        let size = TranscriptSize {
            width: 600,
            height: 120_000,
            messages: 1000,
            partial: false,
        };
        let data = serde_json::to_string(&size).unwrap();
        extent.saved.set(Some(serde_json::from_str(&data).unwrap()));
        assert_eq!(extent.full_height(600, 8000.), 120_000.);
        extent.loaded.set(200);
        assert_eq!(extent.full_height(600, 15000.), 120_000.);
        assert_eq!(extent.full_height(700, 15000.), 75_000.);
        extent.loaded.set(300);
        assert_eq!(extent.full_height(700, 27000.), 75_000.);
        extent.total.set(500);
        assert_eq!(extent.full_height(600, 27000.), 45_000.);
        extent.older.set(false);
        assert_eq!(extent.full_height(600, 43000.), 43_000.);
    }
}
