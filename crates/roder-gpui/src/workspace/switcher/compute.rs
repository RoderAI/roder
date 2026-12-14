use super::*;
use roder::compute::{self as router, KeySource};
use roder::compute::{Action, Page as Sandboxes, Sandbox};

#[derive(Clone)]
pub(super) enum Command {
    Keys,
    PasteKey,
    ConfirmRemove,
    Remove,
    Request(Action),
    Manage(Sandbox),
    ConfirmCreate,
    ConfirmDelete(Sandbox),
    Use(String),
}

pub(super) enum Screen {
    Keys(KeySource, String),
    Remove,
    Loading(Arc<()>),
    List(Sandboxes),
    Manage(Sandbox),
    Create,
    Delete(Sandbox),
    Error(String),
}

fn row(command: Command, title: impl Into<String>, detail: impl Into<String>) -> Row {
    (Choice::Compute(command), title.into(), detail.into())
}

pub(super) fn key_menu() -> Row {
    row(Command::Keys, "ComputeSDK API key", "Manage ›")
}

pub(super) fn provider() -> Row {
    row(
        Command::Request(Action::List(None)),
        "ComputeSDK",
        "Cloud sandboxes ›",
    )
}

impl Screen {
    pub(super) fn choices(&self, query: &str) -> Vec<Row> {
        use Command::*;
        let list = Request(Action::List(None));
        let mut rows = Vec::new();
        match self {
            Self::Loading(_) => {
                return vec![(
                    Choice::Status,
                    "Contacting ComputeSDK…".into(),
                    String::new(),
                )];
            }
            Self::Error(message) => return vec![key_menu(), row(list, message, "Refresh")],
            Self::Keys(source, message) => {
                if !message.is_empty() {
                    rows.push((Choice::Status, message.clone(), String::new()));
                }
                match source {
                    KeySource::Environment => rows.push((
                        Choice::Status,
                        "COMPUTE_API_KEY".into(),
                        "Managed by environment".into(),
                    )),
                    KeySource::Missing => rows.push(row(
                        PasteKey,
                        "Validate and save key from clipboard",
                        "Local only",
                    )),
                    KeySource::Saved => {
                        rows.push(row(
                            PasteKey,
                            "Replace key from clipboard",
                            "Validate first",
                        ));
                        rows.push(row(ConfirmRemove, "Remove saved key…", "This device"));
                    }
                }
                if *source != KeySource::Missing {
                    rows.push(row(list, "Check connection", "List sandboxes"));
                }
            }
            Self::Remove => {
                rows.push(row(Keys, "Cancel", ""));
                rows.push(row(
                    Remove,
                    "Remove key from this device",
                    "Does not revoke key",
                ));
            }
            Self::List(page) => {
                for item in &page.sandboxes {
                    rows.push(row(
                        Manage(item.clone()),
                        item.label.as_deref().unwrap_or(&item.provider),
                        format!("{} · {} · {}", item.provider, item.status, item.id),
                    ));
                }
                if let Some(cursor) = &page.next_cursor {
                    rows.push(row(
                        Request(Action::List(Some(cursor.clone()))),
                        "Next page",
                        "›",
                    ));
                }
                rows.push(row(
                    ConfirmCreate,
                    "New ComputeSDK sandbox…",
                    "Small · billable",
                ));
                rows.push(row(list, "Refresh sandboxes", "First page"));
                rows.push(key_menu());
            }
            Self::Manage(item) => {
                if item.status != "destroyed" {
                    rows.push(row(Use(item.id.clone()), "Use in chat", &item.id));
                    rows.push(row(
                        ConfirmDelete(item.clone()),
                        "Delete sandbox…",
                        "Permanent",
                    ));
                }
                rows.push(row(list, "All sandboxes", "‹"));
            }
            Self::Create => {
                rows.push(row(list, "Cancel", ""));
                rows.push(row(
                    Request(Action::Create),
                    "Create small sandbox",
                    "Billable · saved router",
                ));
            }
            Self::Delete(item) => {
                rows.push(row(Manage(item.clone()), "Cancel", ""));
                rows.push(row(
                    Request(Action::Destroy(item.id.clone())),
                    format!("Delete {}", item.id),
                    "Loses all files",
                ));
            }
        }
        rows.retain(|(_, title, detail)| {
            format!("{title} {detail}").to_lowercase().contains(query)
        });
        rows
    }
}

impl Workspace {
    pub(super) fn compute(
        &mut self,
        mut picker: Switcher,
        command: Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let screen = match command {
            Command::Keys => Screen::Keys(router::key_source(), String::new()),
            Command::ConfirmRemove => Screen::Remove,
            Command::Remove => {
                let message = match router::remove_key() {
                    Ok(()) => "Local key removed. Cloud resources are unchanged.".into(),
                    Err(error) => error.to_string(),
                };
                Screen::Keys(router::key_source(), message)
            }
            Command::Manage(item) => Screen::Manage(item),
            Command::ConfirmCreate => Screen::Create,
            Command::ConfirmDelete(item) => Screen::Delete(item),
            Command::Use(id) => {
                if let Some(editor) = self.editor() {
                    self.send(NativeInput::PositionComposer {
                        thread: editor.thread_id.clone(),
                        line: 0,
                        column: 0,
                        extend: false,
                    });
                    self.event(Event::Paste(format!("Use ComputeSDK sandbox {id} to ")));
                    w.focus(&self.focus, cx);
                    cx.notify();
                    return;
                }
                Screen::Error("Open a chat first.".into())
            }
            request_command @ (Command::Request(_) | Command::PasteKey) => {
                let task = match request_command {
                    Command::PasteKey => {
                        let key = cx
                            .read_from_clipboard()
                            .and_then(|item| item.text())
                            .unwrap_or_default();
                        self.runtime.spawn(async move {
                            let message = match router::save_key(key).await {
                                Ok(()) => "Key verified and saved.".into(),
                                Err(error) => error.to_string(),
                            };
                            Ok(Screen::Keys(router::key_source(), message))
                        })
                    }
                    Command::Request(action) => self
                        .runtime
                        .spawn(async move { action.run().await.map(Screen::List) }),
                    _ => unreachable!(),
                };
                let request = Arc::new(());
                let token = request.clone();

                cx.spawn(async move |this, cx| {
                    let result = task.await.map_err(anyhow::Error::from).and_then(|r| r);
                    let _ = this.update(cx, |app, cx| {
                        if let Some(picker) = &mut app.switcher
                            && let Page::Compute(Screen::Loading(current)) = &picker.page
                            && Arc::ptr_eq(current, &token)
                        {
                            picker.open(Page::Compute(match result {
                                Ok(screen) => screen,
                                Err(err) => Screen::Error(err.to_string()),
                            }));
                            cx.notify();
                        }
                    });
                })
                .detach();
                Screen::Loading(request)
            }
        };
        picker.open(Page::Compute(screen));
        self.switcher = Some(picker);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Choice, Command, Sandbox, Screen};
    #[test]
    fn remove_is_explicit_and_never_the_default() {
        let rows = Screen::Remove.choices("");
        assert_eq!(rows[0].1, "Cancel");
        assert!(matches!(rows[1].0, Choice::Compute(Command::Remove)));
    }
    #[test]
    fn confirmations_default_to_cancel_and_delete_only_the_selected_id() {
        let item = Sandbox {
            id: "selected".into(),
            label: None,
            provider: "cloud".into(),
            status: "running".into(),
        };
        let rows = Screen::Delete(item).choices("");
        assert_eq!(rows[0].1, "Cancel");
        assert!(
            matches!(&rows[1].0,Choice::Compute(Command::Request(Action::Destroy(id))) if id=="selected")
        );
        assert_eq!(Screen::Create.choices("")[0].1, "Cancel");
    }
}
