use std::sync::{Arc, Mutex};

use roder_ext_runner_hosted_common::testing::request_body;

use super::{FakeProcess, ServerState};

pub(super) fn route(
    state: &Arc<Mutex<ServerState>>,
    base: &str,
    request: &str,
) -> (&'static str, String) {
    let first = request.lines().next().unwrap_or_default().to_string();
    state.lock().unwrap().requests.push(request.to_string());

    if !request
        .to_ascii_lowercase()
        .contains("authorization: bearer test-token")
    {
        return ("401 Unauthorized", json_error("missing or invalid token"));
    }

    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let full_path = parts.next().unwrap_or_default();
    let path = full_path.split('?').next().unwrap_or_default();
    let body = request_body(request);

    match (method, path) {
        ("POST", "/sandboxes") => handle_create_sandbox(state, base, body),
        ("GET", "/health") => ("200 OK", "{}".to_string()),
        ("GET", _) if path.starts_with("/sandboxes/by-external-id/") => {
            let ext = path.trim_start_matches("/sandboxes/by-external-id/");
            let guard = state.lock().unwrap();
            match guard.by_external.get(ext) {
                Some(name) => (
                    "200 OK",
                    sandbox_json(base, name, Some(ext), guard.sandbox_specs.get(name)),
                ),
                None => ("404 Not Found", json_error("no sandbox for external id")),
            }
        }
        ("POST", _) if path.starts_with("/sandboxes/") && path.ends_with("/previews") => {
            let port_label = serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|v| v["spec"]["port"].as_u64())
                .unwrap_or(0);
            (
                "200 OK",
                serde_json::json!({
                    "metadata": { "name": format!("port-{port_label}") },
                    "spec": { "url": format!("https://preview.example/port-{port_label}") }
                })
                .to_string(),
            )
        }
        ("PUT", _) if path.starts_with("/sandboxes/") => {
            let name = path.trim_start_matches("/sandboxes/").to_string();
            let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
            let mut guard = state.lock().unwrap();
            if !guard.sandboxes.contains_key(&name) {
                return ("404 Not Found", json_error("sandbox not found"));
            }
            let external = parsed["metadata"]["externalId"]
                .as_str()
                .map(str::to_string)
                .or_else(|| guard.sandboxes.get(&name).cloned().flatten());
            let spec = parsed
                .get("spec")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({}));
            guard.sandboxes.insert(name.clone(), external.clone());
            guard.sandbox_specs.insert(name.clone(), spec.clone());
            if let Some(ext) = &external {
                guard.by_external.insert(ext.clone(), name.clone());
            }
            (
                "200 OK",
                sandbox_json(base, &name, external.as_deref(), Some(&spec)),
            )
        }
        ("GET", _) if path.starts_with("/sandboxes/") => {
            let name = path.trim_start_matches("/sandboxes/");
            let guard = state.lock().unwrap();
            match guard.sandboxes.get(name) {
                Some(external) => (
                    "200 OK",
                    sandbox_json(
                        base,
                        name,
                        external.as_deref(),
                        guard.sandbox_specs.get(name),
                    ),
                ),
                None => ("404 Not Found", json_error("sandbox not found")),
            }
        }
        ("DELETE", _) if path.starts_with("/sandboxes/") => {
            let name = path.trim_start_matches("/sandboxes/").to_string();
            let mut guard = state.lock().unwrap();
            guard.sandboxes.remove(&name);
            guard.sandbox_specs.remove(&name);
            guard.by_external.retain(|_, mapped| mapped != &name);
            ("200 OK", sandbox_json(base, &name, None, None))
        }
        ("POST", "/process") => handle_start_process(state, body),
        ("GET", _) if path.starts_with("/process/") => {
            let name = path.trim_start_matches("/process/");
            let mut guard = state.lock().unwrap();
            let Some(process) = guard.processes.get_mut(name) else {
                return ("404 Not Found", json_error("process not found"));
            };
            if process.status == "running"
                && !process.long_running
                && process.polls >= process.polls_before_terminal
            {
                process.status.clone_from(&process.terminal_status);
            }
            process.polls += 1;
            ("200 OK", process_json(name, process))
        }
        ("DELETE", _) if path.starts_with("/process/") && path.ends_with("/kill") => {
            handle_kill_process(state, path)
        }
        ("PUT", _) if path.starts_with("/filesystem/") => {
            let key = path.trim_start_matches("/filesystem/").to_string();
            let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
            if let Some(content) = parsed["content"].as_str() {
                state.lock().unwrap().files.insert(key, content.to_string());
            }
            ("200 OK", serde_json::json!({ "message": "ok" }).to_string())
        }
        ("GET", _) if path.starts_with("/filesystem/") => {
            let key = path.trim_start_matches("/filesystem/");
            let guard = state.lock().unwrap();
            match guard.files.get(key) {
                Some(content) => (
                    "200 OK",
                    serde_json::json!({ "path": key, "content": content }).to_string(),
                ),
                None => ("404 Not Found", json_error("file not found")),
            }
        }
        ("DELETE", _) if path.starts_with("/filesystem/") => {
            let key = path.trim_start_matches("/filesystem/").to_string();
            state.lock().unwrap().files.remove(&key);
            ("200 OK", serde_json::json!({ "message": "ok" }).to_string())
        }
        _ => ("404 Not Found", json_error("unrouted")),
    }
}

fn handle_create_sandbox(
    state: &Arc<Mutex<ServerState>>,
    base: &str,
    body: &str,
) -> (&'static str, String) {
    let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let name = parsed["metadata"]["name"]
        .as_str()
        .unwrap_or("sandbox")
        .to_string();
    let external = parsed["metadata"]["externalId"]
        .as_str()
        .map(str::to_string);
    let requested_spec = parsed
        .get("spec")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let (external, spec) = {
        let mut guard = state.lock().unwrap();
        // Match `createIfNotExist=true`: an existing sandbox is
        // returned without mutating its current document.
        if !guard.sandboxes.contains_key(&name) {
            guard.sandboxes.insert(name.clone(), external.clone());
            guard.sandbox_specs.insert(name.clone(), requested_spec);
            if let Some(ext) = &external {
                guard.by_external.insert(ext.clone(), name.clone());
            }
        }
        (
            guard.sandboxes.get(&name).cloned().flatten(),
            guard.sandbox_specs.get(&name).cloned(),
        )
    };
    (
        "200 OK",
        sandbox_json(base, &name, external.as_deref(), spec.as_ref()),
    )
}

fn handle_start_process(state: &Arc<Mutex<ServerState>>, body: &str) -> (&'static str, String) {
    let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let command = parsed["command"].as_str().unwrap_or_default().to_string();
    let name = parsed["name"].as_str().unwrap_or("unnamed").to_string();
    let is_cleanup = name.starts_with("roder-cleanup-");
    let (cleanup_should_fail, cleanup_polls_before_terminal) = {
        let mut guard = state.lock().unwrap();
        let should_fail = is_cleanup
            && (guard.fail_descendant_cleanup || guard.descendant_cleanup_failures_remaining > 0);
        if is_cleanup && guard.descendant_cleanup_failures_remaining > 0 {
            guard.descendant_cleanup_failures_remaining -= 1;
        }
        (should_fail, guard.cleanup_polls_before_terminal)
    };
    let stdout = command
        .split_once("; exec echo ")
        .map(|(_, rest)| format!("{rest}\n"))
        .unwrap_or_default();
    let process = FakeProcess {
        long_running: command.contains("long-running")
            || command.contains("detached-signal-ignoring")
            || name.starts_with("roder-standby-grace-"),
        command: command.clone(),
        stdout: stdout.clone(),
        status: "running".to_string(),
        polls: 0,
        polls_before_terminal: if is_cleanup {
            cleanup_polls_before_terminal.max(1)
        } else {
            1
        },
        terminal_status: if cleanup_should_fail {
            "failed".to_string()
        } else {
            "completed".to_string()
        },
    };
    if command.contains("detached-signal-ignoring") {
        let environment = parsed["env"].as_object();
        let tag = environment
            .and_then(|environment| environment.get("RODER_BLAXEL_COMMAND_TAG"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let marker = command
            .split_once("detached-signal-ignoring ")
            .map(|(_, marker)| marker.trim_matches('\'').to_string())
            .unwrap_or_else(|| "detached-leak.txt".to_string());
        state
            .lock()
            .unwrap()
            .tagged_descendants
            .insert(tag.clone(), marker.clone());
        let state = state.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1_500));
            let mut guard = state.lock().unwrap();
            if guard.tagged_descendants.contains_key(&tag) {
                guard.files.insert(marker, "ghost".to_string());
            }
        });
    }
    if is_cleanup && !cleanup_should_fail {
        state
            .lock()
            .unwrap()
            .tagged_descendants
            .retain(|tag, _| !command.contains(&format!("RODER_BLAXEL_COMMAND_TAG={tag}")));
    }
    if command.contains("delayed-registration") {
        let state = state.clone();
        let delayed_name = name.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1_200));
            state
                .lock()
                .unwrap()
                .processes
                .insert(delayed_name, process);
        });
    } else {
        state
            .lock()
            .unwrap()
            .processes
            .insert(name.clone(), process);
    }
    (
        "200 OK",
        serde_json::json!({
            "name": name,
            "pid": "1234",
            "exitCode": null,
            "stdout": stdout,
            "stderr": "",
            "status": "running"
        })
        .to_string(),
    )
}

fn handle_kill_process(state: &Arc<Mutex<ServerState>>, path: &str) -> (&'static str, String) {
    let name = path
        .trim_start_matches("/process/")
        .trim_end_matches("/kill");
    let mut guard = state.lock().unwrap();
    if guard.fail_named_process_kill && !name.starts_with("roder-cleanup-") {
        return (
            "503 Service Unavailable",
            json_error("named process kill unavailable"),
        );
    }
    let delayed_terminal_polls = if name.starts_with("roder-cleanup-") {
        0
    } else {
        guard.killed_user_process_polls_before_terminal
    };
    let Some(process) = guard.processes.get_mut(name) else {
        return ("404 Not Found", json_error("process not found"));
    };
    if delayed_terminal_polls == 0 {
        process.status = "killed".to_string();
    } else {
        process.status = "running".to_string();
        process.long_running = false;
        process.polls = 0;
        process.polls_before_terminal = delayed_terminal_polls;
        process.terminal_status = "killed".to_string();
    }
    (
        "200 OK",
        serde_json::json!({ "message": "Process killed successfully" }).to_string(),
    )
}

fn sandbox_json(
    base: &str,
    name: &str,
    external: Option<&str>,
    spec: Option<&serde_json::Value>,
) -> String {
    let mut metadata = serde_json::json!({
        "name": name,
        "displayName": format!("Sandbox {name}"),
        "labels": { "test": "contract" },
        "url": base,
        "workspace": "fake-workspace",
        "plan": "fake-plan"
    });
    if let Some(ext) = external {
        metadata["externalId"] = serde_json::json!(ext);
    }
    serde_json::json!({
        "metadata": metadata,
        "spec": spec.cloned().unwrap_or_else(|| serde_json::json!({})),
        "events": [],
        "expiresIn": 120,
        "lastUsedAt": "2026-07-21T00:00:00Z",
        "state": "RUNNING",
        "status": "DEPLOYED"
    })
    .to_string()
}

fn json_error(message: &str) -> String {
    serde_json::json!({ "error": message }).to_string()
}

fn process_json(name: &str, process: &FakeProcess) -> String {
    let exit_code = match process.status.as_str() {
        "completed" => serde_json::json!(0),
        "failed" => serde_json::json!(1),
        _ => serde_json::Value::Null,
    };
    serde_json::json!({
        "command": process.command,
        "name": name,
        "pid": "1234",
        "exitCode": exit_code,
        "stdout": process.stdout,
        "stderr": "",
        "status": process.status,
    })
    .to_string()
}
