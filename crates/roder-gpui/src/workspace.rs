mod disclosures;
mod effort;
mod keyboard;
mod render;
mod switcher;
mod tabs;
use crate::session::{SavedSession, SavedTab};
use crate::{input, theme::GROUND};
use crossterm::event::{Event, KeyEventKind};
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeSurface, NativeViewState};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use tokio::runtime::Handle;

struct Tab {
    effort: effort::EffortState,
    id: usize,
    host: Option<String>,
    input: mpsc::Sender<NativeInput>,
    frame: Option<Arc<NativeViewState>>,
    error: Option<String>,
    chat_scroll: ListState,
    disclosures: std::collections::HashMap<String, bool>,
    saved: Option<SavedTab>,
    restoring_draft: bool,
}

pub struct Workspace {
    policy_anchor: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    ultra_track: Entity<effort::UltraTrack>,
    model_anchor: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    tabs: Vec<Tab>,
    active: usize,
    hosts: Vec<String>,
    next_id: usize,
    tab_scroll: ScrollHandle,
    pub(crate) switcher: Option<switcher::Switcher>,
    prefix: bool,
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
        #[cfg(target_os = "macos")]
        crate::motion::refresh(cx);
        #[cfg(target_os = "macos")]
        cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                crate::motion::refresh(cx);
                // Automatic Updates is shared across project processes.
                #[cfg(target_arch = "aarch64")]
                crate::app_menu::refresh(cx);
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut app = Self {
            policy_anchor: Default::default(),
            model_anchor: Default::default(),
            ultra_track: cx.new(|_| effort::UltraTrack),
            project: std::env::current_dir()
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "Workspace".into()),
            tabs: Vec::new(),
            active: 0,
            hosts: saved.hosts,
            next_id: 1,
            tab_scroll: Default::default(),
            switcher: None,
            prefix: false,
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
            app.add(None, None, window, cx);
        } else {
            for tab in saved.tabs {
                app.add(tab.host.clone(), Some(tab), window, cx);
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
        // Closing the last tab closes the window. Keep its last attached
        // thread and draft so reopening can restore a pending daemon request.
        if tabs.is_empty() {
            return;
        }
        let active = self
            .tabs
            .iter()
            .take_while(|t| t.id != self.active)
            .filter(|t| t.saved.is_some())
            .count()
            .min(tabs.len().saturating_sub(1));
        if let Err(e) = (SavedSession {
            hosts: self.hosts.clone(),
            tabs,
            active,
        })
        .save(&self.dir)
        {
            eprintln!("Save workspace: {e}");
        }
    }
    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(|t| t.host.clone());
        self.add(host, None, window, cx);
    }
    fn leave_tab(&self) {
        // Queue after any mic click, even if its recording frame hasn't arrived.
        self.send(NativeInput::CancelDictation);
    }
    fn add(
        &mut self,
        host: Option<String>,
        saved: Option<SavedTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_tab();
        let id = self.next_id;
        self.next_id += 1;
        let (surface, port) = NativeSurface::new();
        self.tabs.push(Tab {
            effort: Default::default(),
            id,
            host: host.clone(),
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
        self.tab_scroll.scroll_to_item(self.tabs.len() - 1);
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
                host,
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
                            let selection = |f: &NativeViewState| {
                                f.palette
                                    .as_ref()
                                    .filter(|p| !p.entries.is_empty() && p.picker != Some("effort"))
                                    .map(|p| (p.picker, p.selected))
                            };
                            if let Some((picker, sel)) = frame.as_deref().and_then(selection)
                                && tab.frame.as_deref().and_then(selection) != Some((picker, sel))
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
                                host: tab.host.clone(),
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
                                        .filter_map(|(_, p, _)| p.clone())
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
                            if save.is_some()
                                && let Some(host) = &tab.host
                                && !app.hosts.contains(host)
                            {
                                app.hosts.push(host.clone());
                            }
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
                                for message in &next.messages {
                                    disclosures::remember_tool_group(
                                        &mut tab.disclosures,
                                        &message.tools,
                                    );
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
                            if frame.as_ref().and_then(|f| f.composer_picker()) != Some("effort") {
                                tab.effort = Default::default();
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

    pub(crate) fn attach_files(&mut self, cx: &mut Context<Self>) {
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
            prompt: Some("Add files".into()),
        });
        cx.spawn(async move |_, _| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = port.send(NativeInput::AttachFiles(paths));
            }
        })
        .detach();
    }
    fn open_folder(&self, window: &Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open workspace in Roder Flash".into()),
        });
        window
            .spawn(cx, async move |cx| {
                let result = async {
                    if let Some(path) = paths.await??.and_then(|paths| paths.into_iter().next()) {
                        std::process::Command::new(std::env::current_exe()?)
                            .args(std::env::args_os().skip(1))
                            .current_dir(path)
                            .spawn()?;
                    }
                    anyhow::Ok(())
                }
                .await;
                if let Err(error) = result {
                    let _ = cx
                        .prompt(
                            PromptLevel::Warning,
                            "Could not open folder",
                            Some(&format!("{error:#}")),
                            &[PromptButton::ok("OK")],
                        )
                        .await;
                }
            })
            .detach();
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
