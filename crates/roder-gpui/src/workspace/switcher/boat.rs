use super::*;
use std::sync::Arc;
mod client;
use client::Machine;

#[derive(Clone)]
pub(super) enum Action {
    List,
    Login(bool),
    Wait(bool),
    Install,
    Manage(Machine),
    ConfirmCreate,
    Create,
    ConfirmStop(Machine),
    Stop(String),
    Desktop(String),
    Resume(String),
    Setup(String),
    Busy,
}

pub(super) enum Screen {
    Loading(Arc<()>, &'static str),
    Machines(Vec<Machine>),
    Manage(Machine),
    ConfirmCreate,
    ConfirmStop(Machine),
    SignedOut,
    Error(String),
    SetupError(String),
}

fn row(action: Action, name: impl Into<String>, detail: impl Into<String>) -> Row {
    (Choice::Boat(action), name.into(), detail.into())
}

impl Screen {
    pub fn choices(&self, query: &str) -> Vec<Row> {
        use self::Action::*;
        let mut rows = Vec::new();
        match self {
            Self::Loading(_, message) => return vec![row(Busy, *message, "")],
            Self::SetupError(message) => {
                rows.push(row(Busy, message, "Setup failed"));
                rows.push(row(List, "View Boat machines", "›"));
            }
            Self::SignedOut | Self::Error(_) => {
                if let Self::Error(message) = self {
                    rows.push(row(List, format!("{message} · Retry"), "Boat"));
                }
                rows.push(row(Login(true), "Sign in to Boat with Google", "Browser"));
                rows.push(row(Login(false), "Sign in to Boat with GitHub", "Browser"));
                if matches!(self, Self::Error(_)) {
                    rows.push(row(Install, "Install Boat CLI", "Instructions ↗"));
                }
            }
            Self::Machines(machines) => {
                for m in machines {
                    rows.push(row(
                        Manage(m.clone()),
                        m.label(),
                        format!("{} · {}", m.state, m.id),
                    ));
                }
                rows.push(row(ConfirmCreate, "New Boat machine…", "Private · 1 hour"));
                rows.push(row(List, "Refresh machines", "Boat"));
            }
            Self::Manage(m) => {
                if m.state == "stopped" {
                    rows.push(row(
                        Resume(m.id.clone()),
                        format!("Resume and connect to {}", m.label()),
                        "Billable",
                    ));
                } else if matches!(m.state.as_str(), "idle" | "running" | "ready" | "active") {
                    rows.push((
                        Choice::Ssh(m.destination()),
                        format!("Connect to {}", m.label()),
                        m.visibility.clone().unwrap_or_default(),
                    ));
                    rows.push(row(
                        Setup(m.destination()),
                        "Set up current GitHub project and connect",
                        "Git clone",
                    ));
                    rows.push(row(Desktop(m.id.clone()), "Open Boat desktop", "Browser ↗"));
                    rows.push(row(ConfirmStop(m.clone()), "Stop machine…", "Snapshot"));
                }
                rows.push(row(List, "All Boat machines", "‹"));
            }
            Self::ConfirmCreate => {
                rows.push(row(List, "Cancel", ""));
                rows.push(row(
                    Create,
                    "Create private machine and open project",
                    "1 hour · Billable",
                ));
            }
            Self::ConfirmStop(m) => {
                rows.push(row(Manage(m.clone()), "Cancel", ""));
                rows.push(row(
                    Stop(m.id.clone()),
                    format!("Stop {} and snapshot", m.label()),
                    "Ends running jobs",
                ));
            }
        }
        rows.retain(|(_, title, detail)| {
            format!("{title} {detail}").to_lowercase().contains(query)
        });
        rows
    }
}

enum Outcome {
    Machines(Vec<Machine>),
    Connect(String),
    Browser(String, Option<bool>),
}

async fn perform(action: Action, project: Option<PathBuf>) -> anyhow::Result<Outcome> {
    use self::Action::*;
    match action {
        List => {}
        Login(google) => {
            if let Some(url) = client::login(google, false).await? {
                return Ok(Outcome::Browser(url, Some(google)));
            }
        }
        Wait(google) => {
            client::login(google, true).await?;
        }
        Desktop(id) => return Ok(Outcome::Browser(client::desktop(&id).await?, None)),
        Stop(id) => client::change("stop", &id).await?,
        Resume(id) => {
            client::change("resume", &id).await?;
            return Ok(Outcome::Connect(format!("boat://{id}")));
        }
        Setup(dest) => {
            return Ok(Outcome::Connect(
                checkout::setup(&dest, &checkout::origin(project).await?).await?,
            ));
        }
        Create => {
            let repo = checkout::origin(project).await.ok();
            let dest = client::create().await?;
            return Ok(Outcome::Connect(if let Some(repo) = repo {
                checkout::setup(&dest, &repo).await?
            } else {
                dest
            }));
        }
        _ => unreachable!(),
    }
    Ok(Outcome::Machines(client::list().await?))
}

impl Workspace {
    pub(super) fn boat(
        &mut self,
        mut picker: Switcher,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use self::Action::*;
        let screen = match action {
            Manage(m) => Screen::Manage(m),
            ConfirmStop(m) => Screen::ConfirmStop(m),
            ConfirmCreate => Screen::ConfirmCreate,
            Install => {
                cx.open_url("https://docs.boat.dev/cli-reference");
                self.switcher = Some(picker);
                return;
            }
            _ => {
                let label = match action {
                    Wait(_) | Login(_) => "Finish signing in to Boat in your browser…",
                    Create => "Creating private machine and preparing workspace…",
                    Stop(_) => "Stopping machine and saving snapshot…",
                    Resume(_) => "Resuming machine…",
                    Setup(_) => "Preparing remote checkout…",
                    Desktop(_) => "Opening desktop…",
                    _ => "Loading Boat machines…",
                };
                let project = self.local_checkout();
                let id = Arc::new(());
                let request = id.clone();
                let setup = matches!(action, Setup(_) | Create);
                let task = self.runtime.spawn(perform(action, project));
                cx.spawn_in(w, async move |this, cx| {
                    let result = task
                        .await
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("Boat task failed")));
                    let _ = this.update_in(cx, |app, w, cx| {
                        let Some(Page::Boat(Screen::Loading(current, _))) =
                            app.switcher.as_ref().map(|s| &s.page)
                        else {
                            return;
                        };
                        if !Arc::ptr_eq(current, &request) {
                            return;
                        }
                        let mut picker = app.switcher.take().unwrap();
                        let screen = match result {
                            Ok(Outcome::Connect(dest)) => {
                                app.open_project(Target::Ssh(dest), w, cx);
                                return;
                            }
                            Ok(Outcome::Browser(url, wait)) => {
                                cx.open_url(&url);
                                if let Some(google) = wait {
                                    app.boat(picker, Wait(google), w, cx);
                                }
                                cx.notify();
                                return;
                            }
                            Ok(Outcome::Machines(list)) => Screen::Machines(list),
                            Err(e) if e.is::<client::SignedOut>() => Screen::SignedOut,
                            Err(e) if setup => Screen::SetupError(e.to_string()),
                            Err(e) => Screen::Error(e.to_string()),
                        };
                        picker.open(Page::Boat(screen));
                        app.switcher = Some(picker);
                        cx.notify();
                    });
                })
                .detach();
                Screen::Loading(id, label)
            }
        };
        picker.open(Page::Boat(screen));
        self.switcher = Some(picker);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Choice, Machine, Page, Screen, Switcher};

    #[test]
    fn machine_state_controls_actions_and_confirmation_defaults() {
        let mut m = Machine {
            id: "bx_a123".into(),
            name: Some("Build".into()),
            state: "idle".into(),
            visibility: None,
        };
        assert!(
            matches!(&Screen::Manage(m.clone()).choices("")[0].0,Choice::Ssh(dest) if dest=="boat://bx_a123")
        );
        for screen in [Screen::ConfirmStop(m.clone()), Screen::ConfirmCreate] {
            assert_eq!(screen.choices("")[0].1, "Cancel");
        }
        m.state = "stopped".into();
        assert!(matches!(
            Screen::Manage(m).choices("")[0].0,
            Choice::Boat(Action::Resume(_))
        ));
    }

    #[test]
    fn boat_search_and_ssh_setup_are_distinct() {
        assert!(matches!(
            Screen::SignedOut.choices("")[0].0,
            Choice::Boat(Action::Login(true))
        ));
        let mut picker = Switcher::default();
        let mut rows = Vec::new();
        picker.add_actions("boat", &mut rows, None);
        assert!(matches!(rows[0].0, Choice::Sandboxes));
        picker.open(Page::Sandboxes);
        assert!(matches!(
            picker.provider_rows("boat")[0].0,
            Choice::Boat(Action::List)
        ));
        picker.open(Page::SetupSsh);
        picker.replace(None, "me@studio");
        rows.clear();
        picker.add_actions("me@studio", &mut rows, None);
        assert!(matches!(&rows[0].0,Choice::CloneSsh(host) if host=="me@studio"));
    }
}
