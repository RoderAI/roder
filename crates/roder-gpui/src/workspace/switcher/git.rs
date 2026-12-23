use super::*;
use crate::{theme::ChromeColors, tool_rows::patch, typography};
use std::{path::Path, sync::Arc};

mod repo;
pub(super) use repo::Action;
use repo::{Operation, Output};

pub(super) enum Screen {
    Busy(Arc<()>, String),
    Result(Output),
    Failed(String),
}

pub(super) fn actions(query: &str, rows: &mut Vec<Row>, root: &Path) {
    for operation in [
        Operation::Branches,
        Operation::Changes,
        Operation::Sync,
        Operation::Pull,
        Operation::Rebase,
    ] {
        let title = operation.title();
        if format!("git {title}").to_lowercase().contains(query) {
            rows.push((
                Choice::Git(Action::Inspect(operation)),
                title.into(),
                format!("Git · {}", root.display()),
            ));
        }
    }
}

impl Screen {
    pub(super) fn searchable(&self) -> bool {
        matches!(self, Self::Result(Output::Branches(..)))
    }

    pub(super) fn choices(&self, query: &str) -> Vec<Row> {
        let Self::Result(Output::Branches(head, names)) = self else {
            return vec![];
        };
        names
            .iter()
            .filter(|name| name.to_lowercase().contains(query))
            .map(|name| {
                if *name == head.branch {
                    (Choice::Status, name.clone(), "Current branch".into())
                } else {
                    (
                        Choice::Git(Action::Switch(head.clone(), name.clone())),
                        name.clone(),
                        format!("From {}", head.branch),
                    )
                }
            })
            .collect()
    }
}

impl Workspace {
    pub(in crate::workspace) fn pick_branch(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.git_action(
            Action::Inspect(Operation::Branches),
            Switcher::default(),
            w,
            cx,
        );
    }

    pub(super) fn git_action(
        &mut self,
        action: Action,
        mut picker: Switcher,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.local_checkout() else {
            return;
        };
        let id = self.active_project_id();
        let project = self.project_mut(id);
        if project.git_busy {
            picker.open(Page::Git(Screen::Failed(
                "Git is already running for this project.".into(),
            )));
            self.switcher = Some(picker);
            cx.notify();
            return;
        }
        project.git_busy = true;
        let label = match &action {
            Action::Inspect(op) => op.title().to_string(),
            Action::Switch(_, name) => format!("Switching to {name}"),
            Action::Confirm(plan) => plan.title(),
        };
        let token = Arc::new(());
        picker.open(Page::Git(Screen::Busy(
            token.clone(),
            format!("{label}…\n{}", root.display()),
        )));
        self.switcher = Some(picker);
        w.focus(&self.focus, cx);
        cx.notify();
        let task = self.runtime.spawn(repo::execute(root, action));
        cx.spawn(async move |this,cx| {
            let result = task.await.unwrap_or_else(|e| Err(e.into()));
            let _ = this.update(cx, |app,cx| {
                if let Some(p) = app.projects.iter_mut().find(|p| p.id == id) {
                    p.git_busy = false;
                }
                if id == app.active_project_id() {
                    app.watch_git(None, cx);
                    app.watch_git(Some(id), cx);
                    app.refresh_project_history(id);
                }
                if let Some(s) = &mut app.switcher
                    && matches!(&s.page, Page::Git(Screen::Busy(current,_)) if Arc::ptr_eq(current,&token))
                {
                    s.open(Page::Git(match result {
                        Ok(output) => Screen::Result(output),
                        Err(error) => Screen::Failed(format!("{error:#}")),
                    }));
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn git_dialog(&self, screen: &Screen, c: ChromeColors, cx: &Context<Self>) -> Div {
        let mut dialog = div()
            .id("git-dialog")
            .role(Role::Dialog)
            .occlude()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(680.))
            .max_w_full()
            .max_h_full()
            .p_4()
            .rounded_xl()
            .bg(c.panel)
            .shadow_lg()
            .text_color(c.ink)
            .text_size(px(typography::PRIMARY));
        let mut buttons = div().flex().justify_end().gap_2().flex_none().child(
            control(
                "close-git",
                if matches!(screen, Screen::Result(Output::Preview(_))) {
                    "Cancel"
                } else {
                    "Close"
                },
            )
            .on_click(cx.listener(|app, _, w, cx| app.dismiss_switcher(w, cx))),
        );
        match screen {
            Screen::Busy(_, label) => dialog = dialog.child(label.clone()),
            Screen::Failed(error) => {
                dialog = dialog
                    .child("Git action failed")
                    .child(div().text_color(c.muted).child(error.clone()))
            }
            Screen::Result(Output::Done(message)) => dialog = dialog.child(message.clone()),
            Screen::Result(Output::Preview(plan)) => {
                let plan = plan.clone();
                dialog = dialog
                    .child(plan.title())
                    .child(div().text_color(c.muted).child(plan.description()));
                buttons = buttons.child(
                    control("confirm-git", plan.button())
                        .bg(c.selected)
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.choose(Choice::Git(Action::Confirm(plan.clone())), w, cx)
                        })),
                );
            }
            Screen::Result(Output::Diff(title, diff)) => {
                let mut added = 0;
                let mut removed = 0;
                let mut body = div()
                    .id("branch-patch")
                    .overflow_scroll()
                    .min_h_0()
                    .max_h(px(520.))
                    .font_family(crate::markdown::MONO)
                    .text_size(px(typography::CODE))
                    .line_height(px(typography::CODE_LINE))
                    .whitespace_nowrap();
                if diff.is_empty() {
                    body = body.child("No tracked changes against base.");
                }
                for line in diff.lines().take(3000) {
                    let color = if line.starts_with('+') && !line.starts_with("+++") {
                        added += 1;
                        patch::change_ink(true, c)
                    } else if line.starts_with('-') && !line.starts_with("---") {
                        removed += 1;
                        patch::change_ink(false, c)
                    } else {
                        c.muted
                    };
                    body = body.child(
                        div()
                            .text_color(color)
                            .child(line.chars().take(2048).collect::<String>()),
                    );
                }
                let text = diff.clone();
                buttons = buttons.child(control("copy-git", "Copy full patch").on_click(
                    move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
                ));
                dialog = dialog
                    .child(title.clone())
                    .child(patch::counts(added, removed, c))
                    .child(body);
                if diff.lines().count() > 3000 || diff.lines().any(|l| l.len() > 2048) {
                    dialog = dialog
                        .child("Showing a limited preview. Copy the full patch for all changes.");
                }
            }
            Screen::Result(Output::Branches(..)) => unreachable!(),
        }
        self.switcher_overlay(cx).child(dialog.child(buttons))
    }
}
