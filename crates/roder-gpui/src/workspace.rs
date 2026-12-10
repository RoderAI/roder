mod disclosures;
mod keyboard;
use crate::session::{SavedSession, SavedTab};
use crate::{
    input,
    theme::{BAR, GROUND},
};
use crossterm::event::{Event, KeyEventKind};
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeSurface, NativeViewState};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use tokio::runtime::Handle;

struct Tab {
    id: usize,
    input: mpsc::Sender<NativeInput>,
    frame: Option<Arc<NativeViewState>>,
    error: Option<String>,
    chat_scroll: ListState,
    disclosures: std::collections::HashMap<String, bool>,
    saved: Option<SavedTab>,
    restoring_draft: bool,
}

pub struct Workspace {
    tabs: Vec<Tab>,
    active: usize,
    next_id: usize,
    args: Vec<String>,
    dir: PathBuf,
    project: String,
    runtime: Handle,
    recording: Option<roder::DesktopRecording>,
    focus: FocusHandle,
    pub(crate) composition: Option<crate::text_input::Composition>,
    pub(crate) layout: std::cell::RefCell<Option<TextLayout>>,
    scroll: UniformListScrollHandle,
    pub(crate) selection: crate::selection::Selection,
}

impl Workspace {
    pub fn new(
        args: Vec<String>,
        runtime: Handle,
        dir: PathBuf,
        saved: SavedSession,
        recording: Option<roder::DesktopRecording>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut app = Self {
            project: std::env::current_dir()
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "Workspace".into()),
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            recording,
            args,
            dir,
            runtime,
            focus,
            composition: None,
            layout: Default::default(),
            scroll: Default::default(),
            selection: Default::default(),
        };
        if saved.tabs.is_empty() || app.args.iter().any(|arg| arg == "resume") {
            app.add(None, window, cx);
        } else {
            for tab in saved.tabs {
                app.add(Some(tab), window, cx);
            }
            app.active = app.tabs[saved.active.min(app.tabs.len() - 1)].id;
        }
        app
    }

    pub(crate) fn editor(&self) -> Option<&NativeViewState> {
        self.tabs
            .iter()
            .find(|t| t.id == self.active)?
            .frame
            .as_deref()
            .filter(|f| f.panel.is_none() && f.palette.is_none())
    }
    fn persist(&self) {
        let tabs = self
            .tabs
            .iter()
            .filter_map(|t| t.saved.clone())
            .collect::<Vec<_>>();
        if tabs.is_empty() {
            return;
        }
        let active = self
            .tabs
            .iter()
            .take_while(|t| t.id != self.active)
            .filter(|t| t.saved.is_some())
            .count()
            .min(tabs.len() - 1);
        if let Err(e) = (SavedSession { tabs, active }).save(&self.dir) {
            eprintln!("Save workspace: {e}");
        }
    }
    fn add(&mut self, saved: Option<SavedTab>, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_id;
        self.next_id += 1;
        let (surface, port) = NativeSurface::new();
        self.tabs.push(Tab {
            id,
            input: port.input,
            frame: None,
            error: None,
            disclosures: Default::default(),
            chat_scroll: ListState::new(0, ListAlignment::Top, px(250.)),
            restoring_draft: saved
                .as_ref()
                .is_some_and(|s| !s.draft.is_empty() || !s.images.is_empty()),
            saved: saved.clone(),
        });
        self.selection.clear();
        self.composition = None;
        self.active = id;
        let args = self.args.clone();
        let handle = self.runtime.clone();
        let recording = self.recording.clone();
        let worker = self.runtime.spawn_blocking(move || {
            handle.block_on(roder::attach_desktop_tab(
                args,
                saved.map(|t| (t.backend, t.thread, t.location)),
                id == 1,
                surface,
                recording,
                id,
            ))
        });
        let mut frames = port.frames;
        cx.spawn(async move |this, cx| {
            while frames.changed().await.is_ok() {
                let frame = frames.borrow_and_update().clone();
                if this
                    .update(cx, |app, cx| {
                        if let (Some(recording), Some(f)) = (&app.recording, &frame)
                            && let Err(error) = recording.capture(id, f)
                        {
                            eprintln!("Recording desktop frame: {error}");
                        }
                        if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == id) {
                            let changed_title = tab.frame.as_ref().map(|f| &f.title)
                                != frame.as_ref().map(|f| &f.title);
                            let selection =
                                |f: &NativeViewState| f.palette.as_ref().map(|p| p.selected);
                            if let Some(sel) = frame.as_deref().and_then(selection)
                                && tab.frame.as_deref().and_then(selection) != Some(sel)
                                && app.active == id
                            {
                                app.scroll.scroll_to_item(sel, ScrollStrategy::Center);
                            }
                            // The first snapshot contains the server transcript. Restore the
                            // local draft once the saved thread has actually attached.
                            if tab.restoring_draft
                                && let (Some(f), Some(saved)) = (&frame, &tab.saved)
                            {
                                if f.session_thread_id == saved.thread
                                    && f.composer.is_empty()
                                    && tab.frame.is_none()
                                {
                                    let _ = tab.input.send(NativeInput::RestoreDraft {
                                        thread: saved.thread.clone(),
                                        text: saved.draft.clone(),
                                        paths: saved.images.clone(),
                                    });
                                } else {
                                    tab.restoring_draft = false;
                                }
                            }
                            let save = frame.as_ref().map(|f| SavedTab {
                                backend: f.backend.clone(),
                                location: f.location.clone(),
                                thread: f.session_thread_id.clone(),
                                images: if tab.restoring_draft {
                                    tab.saved
                                        .as_ref()
                                        .map(|s| s.images.clone())
                                        .unwrap_or_default()
                                } else {
                                    f.attachments
                                        .iter()
                                        .filter_map(|(_, p)| p.clone())
                                        .collect()
                                },
                                draft: if tab.restoring_draft {
                                    tab.saved
                                        .as_ref()
                                        .map(|s| s.draft.clone())
                                        .unwrap_or_default()
                                } else {
                                    f.composer.clone()
                                },
                            });
                            let changed = tab.saved != save;
                            if changed {
                                tab.saved = save;
                            }
                            if let Some(next) = &frame {
                                if tab
                                    .frame
                                    .as_ref()
                                    .is_some_and(|old| old.thread_id != next.thread_id)
                                {
                                    tab.disclosures.clear();
                                }
                                if app.active == id
                                    && tab.frame.as_ref().is_some_and(|f| {
                                        f.thread_id != next.thread_id
                                            || next.loaded_history_items > f.loaded_history_items
                                    })
                                {
                                    app.selection.clear();
                                }
                                crate::conversation::update_list(
                                    &tab.chat_scroll,
                                    tab.frame.as_deref(),
                                    next,
                                );
                            }
                            tab.frame = frame;
                            if changed {
                                app.persist();
                            }
                            if app.active == id || changed_title {
                                cx.notify();
                            }
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = worker.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                if let Err(err) = result {
                    if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == id) {
                        tab.error = Some(format!("{err:#}"));
                    }
                } else {
                    app.remove(id);
                }
                cx.notify();
            });
        })
        .detach();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn remove(&mut self, id: usize) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            self.selection.clear();
            self.composition = None;
            self.tabs.remove(i);
            if self.active == id {
                self.active = self.tabs.get(i).or(self.tabs.last()).map_or(0, |t| t.id);
            }
            self.persist();
        }
    }
    pub(crate) fn send(&self, event: NativeInput) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) {
            let _ = tab.input.send(event);
        }
    }
    pub(crate) fn event(&self, event: Event) {
        self.send(NativeInput::Event(event));
    }

    pub(crate) fn attach_images(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .map(|t| t.input.clone())
        else {
            return;
        };
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach images".into()),
        });
        cx.spawn(async move |_, _| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = port.send(NativeInput::AttachImages(paths));
            }
        })
        .detach();
    }
    fn open_folder(&self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open workspace in Roder Flash".into()),
        });
        let args = std::env::args().skip(1).collect::<Vec<_>>();
        cx.spawn(async move |_, _| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.first()
            {
                let exe = std::env::current_exe()?;
                std::process::Command::new(exe)
                    .args(args)
                    .current_dir(path)
                    .spawn()?;
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }
    fn toolbar(&self, colors: crate::theme::ChromeColors, cx: &Context<Self>) -> Div {
        let mut tabs = div()
            .id("tabs")
            .flex()
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap_1();
        for tab in &self.tabs {
            let id = tab.id;
            let label = tab
                .frame
                .as_ref()
                .map_or_else(|| format!("Thread {id}"), |f| f.title.clone());
            tabs = tabs.child(
                control(("tab", id), label)
                    .role(Role::Tab)
                    .when(id == self.active, |d| {
                        d.bg(colors.selected).text_color(colors.selected_ink)
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.selection.clear();
                        app.composition = None;
                        app.active = id;
                        app.persist();
                        w.focus(&app.focus, cx);
                        cx.notify();
                    })),
            );
        }
        div()
            .h(px(BAR))
            .px(px(18.))
            .gap_1()
            .flex()
            .items_center()
            .flex_none()
            .bg(colors.panel)
            .border_b_1()
            .border_color(colors.border)
            .child(
                control("workspace-folder", self.project.clone())
                    .aria_label("Open workspace folder")
                    .text_color(colors.muted)
                    .on_click(cx.listener(|app, _, _, cx| app.open_folder(cx))),
            )
            .child(div().h(px(16.)).w(px(1.)).bg(colors.border).mx_1())
            .child(tabs)
            .child(
                control("new-tab", "+  New tab")
                    .on_click(cx.listener(|app, _, w, cx| app.add(None, w, cx))),
            )
            .child(
                control("threads", "Threads")
                    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Threads))),
            )
            .child(
                control("commands", "Commands")
                    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Commands))),
            )
            .child(
                control("close", "×")
                    .aria_label("Close tab")
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.remove(app.active);
                        cx.notify();
                    })),
            )
    }
}

pub(crate) fn control(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .rounded_md()
        .px_2()
        .py_1()
        .cursor_pointer()
        .text_size(px(13.))
        .hover(|d| d.bg(rgba(0x88888830)))
        .child(label)
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.selection.begin_frame();
        let tab = self.tabs.iter().find(|t| t.id == self.active);
        let colors = crate::theme::ChromeColors::new(tab.and_then(|t| t.frame.as_deref()));
        let field_focused = tab
            .and_then(|t| t.frame.as_ref())
            .is_some_and(|f| f.panel.as_ref().is_none_or(|p| p.field.is_some()));
        let view = match tab {
            None => {
                window.remove_window();
                div().into_any_element()
            }
            Some(t) if t.error.is_some() => div()
                .p_4()
                .child(t.error.clone().unwrap_or_default())
                .into_any_element(),
            Some(t) => match &t.frame {
                Some(f) if f.panel.is_some() => {
                    crate::conversation::panel(f, &self.focus, cx).into_any_element()
                }
                Some(f) if f.palette.is_some() => {
                    crate::palette::panel(f.clone(), &self.scroll, &self.focus, cx)
                        .into_any_element()
                }
                Some(f) => crate::conversation::conversation(
                    f.clone(),
                    &t.chat_scroll,
                    &self.focus,
                    &self.project,
                    self,
                    cx,
                )
                .into_any_element(),
                None => div().p_4().child("Opening thread…").into_any_element(),
            },
        };
        let focus = self.focus.clone();
        let entity = cx.entity();
        let input = canvas(
            |_, _, _| {},
            move |bounds, _, w, cx| {
                w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
            },
        )
        .absolute()
        .left(px(18.))
        .bottom(px(70.))
        .w(px(12.))
        .h(px(24.));
        div()
            .id("workspace")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(GROUND))
            .text_color(colors.ink)
            .when(!field_focused, |d| d.track_focus(&self.focus))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(|app, e: &KeyUpEvent, _, _| {
                if let Some(event) = input::key(&e.keystroke, KeyEventKind::Release) {
                    app.event(event);
                }
            }))
            .child(self.toolbar(colors, cx))
            .child(view)
            .child(input)
    }
}
