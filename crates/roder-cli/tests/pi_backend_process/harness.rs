use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub(crate) const FAKE_PI: &str = include_str!("fake_pi.py");

pub(crate) struct Server {
    pub(crate) child: Child,
    pub(crate) stdin: ChildStdin,
    pub(crate) messages: Receiver<Value>,
    pub(crate) notifications: Vec<Value>,
    pub(crate) deadline: Instant,
    pub(crate) workspace: tempfile::TempDir,
}
impl Server {
    pub(crate) fn start() -> Self {
        Self::start_with_mode("default")
    }

    pub(crate) fn start_with_mode(mode: &str) -> Self {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        let pi = root.join("pi");
        std::fs::write(&pi, FAKE_PI).unwrap();
        std::fs::set_permissions(pi, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(root.join("workspace-marker"), []).unwrap();
        let path = std::env::join_paths(
            std::iter::once(root.to_owned())
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_roder"))
            .args(["app-server", "--backend", "pi", "--mode", mode])
            .current_dir(root)
            .env("PATH", path)
            .env("RODER_CONFIG_DIR", root.join("config"))
            .env("RODER_DATA_DIR", root.join("data"))
            .env("RODER_PROVIDER", "mock")
            .env("PI_CODING_AGENT_DIR", root.join("pi-agent"))
            .env("PI_CODING_AGENT_SESSION_DIR", root.join("pi-sessions"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(root.join("stderr")).unwrap())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, messages) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(serde_json::from_str(&line).unwrap()).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            messages,
            notifications: Vec::new(),
            deadline: Instant::now() + Duration::from_secs(30),
            workspace,
        }
    }

    pub(crate) fn receive(&self) -> Value {
        self.messages
            .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|error| {
                panic!(
                    "app-server stdout: {error}; stderr: {}",
                    std::fs::read_to_string(self.workspace.path().join("stderr"))
                        .unwrap_or_default()
                )
            })
    }

    pub(crate) fn request(&mut self, id: u32, method: &str, params: Value) -> Value {
        writeln!(
            self.stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        loop {
            let message = self.receive();
            if message["id"] == id {
                return message;
            }
            self.notifications.push(message);
        }
    }

    pub(crate) fn wait_for_completion(&mut self, turn_id: &Value, status: &str) {
        loop {
            if let Some(completion) = self
                .notifications
                .iter()
                .find(|n| n["method"] == "turn/completed" && n["params"]["turn"]["id"] == *turn_id)
            {
                assert_eq!(
                    completion["params"]["turn"]["status"], status,
                    "{completion}"
                );
                return;
            }
            let message = self.receive();
            self.notifications.push(message);
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
