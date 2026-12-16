use super::Target;
use alacritty_terminal::{
    Term,
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    sync::FairMutex,
    term::{Config, TermMode},
    tty,
};
use roder_app_client::remote_client_stdio::RemoteShell;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Size {
    pub cols: u16,
    pub rows: u16,
    pub width: u16,
    pub height: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

impl Size {
    fn window(self) -> WindowSize {
        WindowSize {
            num_cols: self.cols,
            num_lines: self.rows,
            cell_width: self.width,
            cell_height: self.height,
        }
    }
}

pub(super) struct Proxy {
    events: mpsc::Sender<()>,
    channel: OnceLock<EventLoopSender>,
    status: Mutex<(String, bool)>,
    size: Mutex<Size>,
}

impl Proxy {
    fn send(&self, msg: Msg) {
        if let Some(tx) = self.channel.get() {
            let _ = tx.send(msg);
        }
    }

    fn write(&self, text: String) {
        self.send(Msg::Input(text.into_bytes().into()));
    }
}

#[derive(Clone)]
pub(super) struct Listener(Arc<Proxy>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let p = &self.0;
        match event {
            Event::Title(title) => {
                p.status.lock().unwrap().0 = title
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(128)
                    .collect()
            }
            Event::ResetTitle => p.status.lock().unwrap().0.clear(),
            Event::ChildExit(_) | Event::Exit => p.status.lock().unwrap().1 = true,
            Event::PtyWrite(s) => return p.write(s),
            Event::ColorRequest(i, reply) => return p.write(reply(super::paint::palette(i))),
            Event::TextAreaSizeRequest(reply) => {
                return p.write(reply(p.size.lock().unwrap().window()));
            }
            Event::Wakeup | Event::Bell => (),
            // Never grant shell output implicit access to the system clipboard.
            _ => return,
        }
        let _ = p.events.try_send(());
    }
}

pub(super) struct Session {
    pub term: Arc<FairMutex<Term<Listener>>>,
    proxy: Arc<Proxy>,
    pub size: Size,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Program {
    Shell,
    ClaudeLogin,
}

fn options(target: &Target, program: Program) -> anyhow::Result<tty::Options> {
    let mut opts = tty::Options::default();
    for (k, v) in [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("TERM_PROGRAM", "Roder Flash"),
    ] {
        opts.env.insert(k.into(), v.into());
    }
    match target {
        Target::Local(dir) => {
            anyhow::ensure!(dir.is_dir(), "Project folder is unavailable");
            opts.working_directory = Some(dir.clone());
            if program == Program::ClaudeLogin {
                let (cli, path) = roder::desktop_claude().ok_or_else(|| {
                    anyhow::anyhow!("Claude Code CLI not found. Install Claude Code and try again.")
                })?;
                opts.env.insert(
                    "PATH".into(),
                    path.into_string()
                        .map_err(|_| anyhow::anyhow!("Invalid Claude search path"))?,
                );
                opts.shell = Some(login_shell(cli));
                opts.drain_on_exit = true;
            }
        }
        Target::Ssh(destination) => {
            anyhow::ensure!(
                program == Program::Shell,
                "Sign in to Claude on the remote host"
            );
            let (remote, path) = roder::remote_shell(destination)?;
            let (exe, mut args) = match remote {
                RemoteShell::OpenSsh(mut args) => {
                    args.retain(|arg| arg != "-T");
                    args.insert(0, "-tt".into());
                    ("ssh".into(), args)
                }
                RemoteShell::Boat(id) => {
                    let boat = roder_app_client::remote_client_stdio::boat_cli();
                    let exe = boat
                        .as_std()
                        .get_program()
                        .to_str()
                        .ok_or_else(|| anyhow::anyhow!("Invalid Boat executable path"))?;
                    (
                        exe.to_owned(),
                        vec!["--no-update".into(), "ssh".into(), "--tty".into(), id],
                    )
                }
                RemoteShell::Compute(_) => {
                    anyhow::bail!("ComputeSDK requires a remote terminal stream")
                }
            };
            if let Some(path) = path {
                let dir = path.replace('\'', "'\\''");
                args.push(format!("cd '{dir}' && exec \"${{SHELL:-/bin/sh}}\" -l"));
            }
            opts.shell = Some(tty::Shell::new(exe, args));
        }
    }
    Ok(opts)
}

fn login_shell(cli: std::path::PathBuf) -> tty::Shell {
    tty::Shell::new(
        cli.to_string_lossy().into_owned(),
        vec!["auth".into(), "login".into()],
    )
}

impl Session {
    pub fn open(target: &Target, program: Program) -> anyhow::Result<(Self, mpsc::Receiver<()>)> {
        let opts = options(target, program)?;
        let (session, rx) = Self::grid();
        let pty = tty::new(&opts, session.size.window(), 0)?;
        let io = EventLoop::new(
            session.term.clone(),
            Listener(session.proxy.clone()),
            pty,
            true,
            false,
        )?;
        let _ = session.proxy.channel.set(io.channel());
        io.spawn();
        Ok((session, rx))
    }

    fn grid() -> (Self, mpsc::Receiver<()>) {
        let size = Size {
            cols: 100,
            rows: 24,
            width: 9,
            height: 19,
        };
        let (events, rx) = mpsc::channel(1);
        let proxy = Arc::new(Proxy {
            events,
            channel: OnceLock::new(),
            status: Default::default(),
            size: Mutex::new(size),
        });
        let listener = Listener(proxy.clone());
        let term = Arc::new(FairMutex::new(Term::new(
            Config {
                scrolling_history: 20_000,
                ..Default::default()
            },
            &size,
            listener,
        )));
        (Self { term, proxy, size }, rx)
    }

    pub fn resize(&mut self, size: Size) {
        if self.size == size {
            return;
        }
        self.size = size;
        *self.proxy.size.lock().unwrap() = size;
        self.term.lock().resize(size);
        self.proxy.send(Msg::Resize(size.window()));
    }

    pub fn status(&self) -> (String, bool) {
        self.proxy.status.lock().unwrap().clone()
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    pub fn focus(&self, focused: bool) {
        if self.mode().contains(TermMode::FOCUS_IN_OUT) {
            self.proxy
                .write(if focused { "\x1b[I" } else { "\x1b[O" }.into());
        }
    }

    pub fn input(&self, data: impl Into<Vec<u8>>) {
        let mut t = self.term.lock();
        t.selection = None;
        if t.grid().display_offset() > 0 {
            t.scroll_display(Scroll::Bottom);
        }
        drop(t);
        self.proxy.send(Msg::Input(data.into().into()));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.proxy.send(Msg::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::vte::ansi::Processor;

    #[test]
    fn login_rejects_remote_projects() {
        assert!(options(&Target::Ssh("remote".into()), Program::ClaudeLogin).is_err());
    }

    #[test]
    fn boat_uses_a_remote_pty_and_rejects_invalid_destinations() {
        let target = Target::Ssh("boat://bx_jpan2g3s/work/my project's files".into());
        let opts = options(&target, Program::Shell).unwrap();
        assert!(opts.working_directory.is_none());
        assert!(opts.shell.is_some());
        assert!(options(&Target::Ssh("boat://--help".into()), Program::Shell).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn login_runs_interactively_with_fixed_arguments() {
        use std::{fs, os::unix::fs::PermissionsExt, process::Command};
        // Isolate the CLI override from concurrent tests.
        const CHILD: &str = "RODER_TEST_LOGIN_PTY";
        if let Some(dir) = std::env::var_os(CHILD) {
            let (session, _) =
                Session::open(&Target::Local(dir.into()), Program::ClaudeLogin).unwrap();
            for _ in 0..200 {
                if session.status().1 {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            panic!("test CLI did not exit");
        }
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("fake claude");
        fs::write(
            &cli,
            "#!/bin/sh\n[ -t 0 ] && [ -t 1 ] && printf '%s\\n' \"$@\" > args\n",
        )
        .unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .arg("login_runs_interactively_with_fixed_arguments")
            .env(CHILD, dir.path())
            .env("RODER_CLAUDE_CODE_CLI_PATH", cli)
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(
            fs::read_to_string(dir.path().join("args")).unwrap(),
            "auth\nlogin\n"
        );
    }

    #[test]
    fn grid_handles_title_resize_fullscreen_and_exit() {
        let (mut shell, mut rx) = Session::grid();
        let mut parser = Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
        parser.advance(
            &mut *shell.term.lock(),
            b"\x1b]2;Editor\x07\x1b[?2004h\x1b[?1049h",
        );
        assert!(
            shell
                .mode()
                .contains(TermMode::ALT_SCREEN | TermMode::BRACKETED_PASTE)
        );
        assert_eq!(shell.status(), ("Editor".into(), false));
        assert!(rx.try_recv().is_ok());
        shell.resize(Size {
            rows: 32,
            cols: 91,
            ..shell.size
        });
        parser.advance(&mut *shell.term.lock(), b"\x1b[?1049l");
        assert!(!shell.mode().contains(TermMode::ALT_SCREEN));
        assert_eq!(shell.term.lock().columns(), 91);
        assert_eq!(shell.term.lock().screen_lines(), 32);
        shell.term.lock().exit();
        assert!(shell.status().1);
    }
}
