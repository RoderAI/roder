#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use roder_ext_runner_hosted_common::testing::format_http_response;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

mod routes;

/// In-memory fake of the Blaxel control plane + per-sandbox API. Routes by
/// method/path, stores written files, and tracks external-id -> name mappings
/// so resume/rejoin flows can be exercised offline.
#[derive(Clone)]
pub struct FakeBlaxelServer {
    base_url: String,
    state: Arc<Mutex<ServerState>>,
}

#[derive(Default)]
pub(super) struct ServerState {
    pub(super) requests: Vec<String>,
    pub(super) sandboxes: HashMap<String, Option<String>>,
    pub(super) sandbox_specs: HashMap<String, serde_json::Value>,
    pub(super) by_external: HashMap<String, String>,
    pub(super) files: HashMap<String, String>,
    pub(super) processes: HashMap<String, FakeProcess>,
    pub(super) tagged_descendants: HashMap<String, String>,
    pub(super) fail_descendant_cleanup: bool,
    pub(super) descendant_cleanup_failures_remaining: usize,
    pub(super) fail_named_process_kill: bool,
    pub(super) cleanup_polls_before_terminal: usize,
    pub(super) killed_user_process_polls_before_terminal: usize,
}

#[derive(Clone)]
pub(super) struct FakeProcess {
    pub(super) command: String,
    pub(super) stdout: String,
    pub(super) status: String,
    pub(super) polls: usize,
    pub(super) polls_before_terminal: usize,
    pub(super) long_running: bool,
    pub(super) terminal_status: String,
}

impl FakeBlaxelServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(ServerState::default()));
        let server = Self {
            base_url: base_url.clone(),
            state: state.clone(),
        };
        let handler_base = base_url.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(_) => break,
                };
                let state = state.clone();
                let base = handler_base.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0_u8; 65536];
                    let read = socket.read(&mut buffer).await.unwrap_or(0);
                    if read == 0 {
                        return;
                    }
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    let (status, body) = routes::route(&state, &base, &request);
                    let response = format_http_response(status, "application/json", &body);
                    let _ = socket.write_all(response.as_bytes()).await;
                });
            }
        });
        server
    }

    pub fn base_url(&self) -> String {
        self.base_url.clone()
    }

    pub fn requests(&self) -> Vec<String> {
        self.state.lock().unwrap().requests.clone()
    }

    pub fn has_process(&self) -> bool {
        !self.state.lock().unwrap().processes.is_empty()
    }

    pub fn has_process_request(&self) -> bool {
        self.state
            .lock()
            .unwrap()
            .requests
            .iter()
            .any(|request| request.starts_with("POST /process "))
    }

    pub fn has_tagged_descendant(&self) -> bool {
        !self.state.lock().unwrap().tagged_descendants.is_empty()
    }

    pub fn has_file(&self, path: &str) -> bool {
        self.state.lock().unwrap().files.contains_key(path)
    }

    pub fn fail_descendant_cleanup(&self, fail: bool) {
        self.state.lock().unwrap().fail_descendant_cleanup = fail;
    }

    pub fn fail_next_descendant_cleanups(&self, count: usize) {
        self.state
            .lock()
            .unwrap()
            .descendant_cleanup_failures_remaining = count;
    }

    pub fn fail_named_process_kill(&self, fail: bool) {
        self.state.lock().unwrap().fail_named_process_kill = fail;
    }

    pub fn set_cleanup_polls_before_terminal(&self, polls: usize) {
        self.state.lock().unwrap().cleanup_polls_before_terminal = polls;
    }

    pub fn delay_killed_user_process_for_polls(&self, polls: usize) {
        self.state
            .lock()
            .unwrap()
            .killed_user_process_polls_before_terminal = polls;
    }

    pub fn terminate_user_processes_without_exit(&self) {
        for (name, process) in &mut self.state.lock().unwrap().processes {
            if !name.starts_with("roder-cleanup-") {
                process.status = "killed".to_string();
            }
        }
    }
}
