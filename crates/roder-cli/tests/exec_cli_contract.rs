//! `roder exec` as scripts use it: options, piped input, resuming, and
//! output pipes that close or stall. Runs the real binary offline.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Env {
    root: tempfile::TempDir,
}

impl Env {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for dir in ["home", "a", "b"] {
            std::fs::create_dir(root.path().join(dir)).unwrap();
        }
        Self { root }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn command(&self, workspace: &str, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_roder"));
        command
            .arg("exec")
            .args(args)
            .current_dir(self.path(workspace))
            .env("RODER_CONFIG_DIR", self.path("home"))
            .env("RODER_DATA_DIR", self.path("home"))
            .env_remove("RODER_PROVIDER")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn run(&self, workspace: &str, args: &[&str]) -> Output {
        self.command(workspace, args).output().unwrap()
    }

    fn run_with_input(&self, workspace: &str, args: &[&str], input: &[u8]) -> Output {
        let mut child = self
            .command(workspace, args)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    }

    /// Runs successfully in JSON mode and returns the thread ID.
    fn thread(&self, workspace: &str, args: &[&str]) -> String {
        let output = self.run(workspace, &[&["--json"], args].concat());
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        thread_id(&output.stdout)
    }

    fn turn_params(&self, transcript: &Path) -> serde_json::Value {
        std::fs::read_to_string(transcript)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .find_map(|record| find_turn_params(&record))
            .expect("turn/start in transcript")
    }

    fn has_threads(&self) -> bool {
        std::fs::read_dir(self.path("home/threads")).is_ok_and(|mut threads| {
            threads.any(|thread| thread.is_ok_and(|thread| thread.path().is_dir()))
        })
    }
}

fn find_turn_params(value: &serde_json::Value) -> Option<serde_json::Value> {
    if value["method"] == "turn/start" {
        return Some(value["params"].clone());
    }
    match value {
        serde_json::Value::Object(fields) => fields.values().find_map(find_turn_params),
        serde_json::Value::Array(items) => items.iter().find_map(find_turn_params),
        _ => None,
    }
}

fn thread_id(stdout: &[u8]) -> String {
    let first = stdout.split(|byte| *byte == b'\n').next().unwrap();
    let event: serde_json::Value = serde_json::from_slice(first).unwrap();
    assert_eq!(event["type"], "thread.started");
    event["thread_id"].as_str().unwrap().to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn signal(child: &Child, signal: &str) {
    let status = Command::new("kill")
        .args([signal, &child.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
}

fn wait_within(child: &mut Child, limit: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("roder exec did not exit within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn unknown_options_fail_before_anything_runs() {
    let env = Env::new();
    for args in [
        &["--modle", "roder/mock/mock", "hi"][..],
        &["hi", "--jsno"],
        &["--yolo", "hi"],
    ] {
        let output = env.run("a", args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(stderr(&output).contains("unknown option"), "{args:?}");
    }
    assert!(!env.has_threads());

    let literal = env.run("a", &["--", "--jsno"]);
    assert!(literal.status.success(), "{}", stderr(&literal));
}

#[test]
fn prompt_piped_input_and_run_settings_reach_the_turn() {
    let env = Env::new();
    let transcript = env.path("transcript.jsonl");
    let record = format!("--record-api-transcript={}", transcript.display());

    let output = env.run_with_input(
        "a",
        &[&record, "--service-tier", "priority", "review this"],
        b"+added \xff line\n",
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let params = env.turn_params(&transcript);
    assert_eq!(
        params["prompt"],
        "review this\n\n<stdin>\n+added \u{fffd} line\n</stdin>"
    );
    assert_eq!(params["serviceTier"], "priority");

    for (args, input, prompt) in [
        (&["review this"][..], "", "review this"),
        (&["-"], "from stdin", "from stdin"),
        (&[], "from stdin", "from stdin"),
    ] {
        let output = env.run_with_input("a", &[&[&*record], args].concat(), input.as_bytes());
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(env.turn_params(&transcript)["prompt"], prompt, "{args:?}");
    }
}

#[test]
fn resume_last_stays_in_this_directory_unless_all_is_given() {
    let env = Env::new();
    let in_a = env.thread("a", &["one"]);
    let in_b = env.thread("b", &["two"]);

    assert_eq!(env.thread("a", &["resume", "--last", "go"]), in_a);
    assert_eq!(env.thread("b", &["resume", "--last", "go"]), in_b);
    assert_eq!(env.thread("a", &["resume", "--last", "--all", "go"]), in_b);
    assert_eq!(env.thread("b", &["resume", &in_a, "go"]), in_a);

    std::fs::create_dir(env.path("c")).unwrap();
    let none = env.run("c", &["resume", "--last", "go"]);
    assert_eq!(none.status.code(), Some(1));
    assert!(stderr(&none).contains("--all"), "{}", stderr(&none));
}

#[test]
fn resume_uses_the_threads_model_unless_model_is_given() {
    let env = Env::new();
    let thread = env.thread("a", &["one"]);
    let transcript = env.path("transcript.jsonl");
    let record = format!("--record-api-transcript={}", transcript.display());

    env.thread("a", &["resume", &thread, &record, "go"]);
    assert!(
        env.turn_params(&transcript)
            .get("model")
            .is_none_or(|m| m.is_null())
    );

    let args = [
        "--model",
        "roder/mock/mock",
        "resume",
        &thread,
        &record,
        "go",
    ];
    assert_eq!(env.thread("a", &args), thread);
    assert_eq!(env.turn_params(&transcript)["model"], "roder/mock/mock");
}

#[test]
fn image_files_reach_the_turn_as_data() {
    let env = Env::new();
    std::fs::write(env.path("a/x.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::write(env.path("a/x.txt"), "text").unwrap();
    let transcript = env.path("transcript.jsonl");
    let record = format!("--record-api-transcript={}", transcript.display());
    let model = ["--model", "roder/mock/mock"];
    // The mock model takes no images, so only the request matters here.
    env.run(
        "a",
        &[&model[..], &["--image", "x.png", &record, "hi"]].concat(),
    );
    assert_eq!(
        env.turn_params(&transcript)["input"][0]["imageUrl"],
        "data:image/png;base64,iVBORw0KGgo="
    );

    let output = env.run("a", &[&model[..], &["--image", "x.txt", "hi"]].concat());
    assert!(!output.status.success());
    assert!(stderr(&output).contains("x.txt is not a PNG"));
}

#[test]
fn a_reader_that_closes_early_ends_the_run_without_a_crash() {
    let env = Env::new();
    let mut child = env.command("a", &["--json", "hi"]).spawn().unwrap();
    drop(child.stdout.take());
    let status = wait_within(&mut child, Duration::from_secs(30));
    let mut errors = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut errors)
        .unwrap();
    // The turn may finish before the closed pipe is noticed; either is clean.
    assert!(matches!(status.code(), Some(0 | 1)), "{status:?}: {errors}");
    assert!(!errors.contains("panicked"), "{errors}");
}

#[test]
fn a_run_with_both_outputs_closed_still_exits_normally() {
    let env = Env::new();
    let mut child = env.command("a", &["--json", "hi"]).spawn().unwrap();
    drop(child.stdout.take());
    drop(child.stderr.take());
    let status = wait_within(&mut child, Duration::from_secs(30));
    assert!(status.code().is_some(), "{status:?}");
}

/// Waits for the model request, failing with the child's error if it exits.
fn accept_request(listener: &std::net::TcpListener, child: &mut Child) -> std::net::TcpStream {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok((stream, _)) = listener.accept() {
            return stream;
        }
        let exited = child.try_wait().unwrap();
        if exited.is_some() || Instant::now() > deadline {
            let _ = child.kill();
            let mut errors = String::new();
            let mut stderr = child.stderr.take().unwrap();
            stderr.read_to_string(&mut errors).unwrap();
            panic!("no model request; exited: {exited:?}: {errors}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A provider that accepts the request and never answers.
fn silent_provider(env: &Env) -> (std::net::TcpListener, String) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let config = format!(
        "[providers.silent]\nbase_url = \"http://{}/v1\"\nprotocol = \"chat_completions\"\napi_key = \"test\"\nmodels = [\"m\"]\n",
        listener.local_addr().unwrap()
    );
    std::fs::write(env.path("home/config.toml"), config).unwrap();
    (listener, "roder/silent/m".to_string())
}

#[test]
fn signals_interrupt_a_running_turn_and_report_it() {
    for name in ["-INT", "-TERM"] {
        let env = Env::new();
        let (listener, model) = silent_provider(&env);
        let mut child = env
            .command("a", &["--json", "--model", &model, "hi"])
            .spawn()
            .unwrap();
        let _request = accept_request(&listener, &mut child);
        signal(&child, name);
        let status = wait_within(&mut child, Duration::from_secs(20));
        assert_eq!(status.code(), Some(1), "{name}: {status:?}");
        let last = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map_while(Result::ok)
            .last()
            .unwrap();
        assert!(last.contains("turn.failed"), "{name}: {last}");
    }
}

#[test]
fn closing_the_output_interrupts_a_turn_that_is_still_running() {
    let env = Env::new();
    // Keeps the listener open; the run may stop before it even connects.
    let (_listener, model) = silent_provider(&env);
    let mut child = env
        .command("a", &["--json", "--model", &model, "hi"])
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let status = wait_within(&mut child, Duration::from_secs(20));
    assert_eq!(status.code(), Some(1));
}

#[test]
fn a_reader_that_stops_reading_cannot_keep_a_signal_from_ending_the_run() {
    let env = Env::new();
    let (listener, model) = silent_provider(&env);
    let mut child = env
        .command("a", &["--json", "--model", &model, "hi"])
        .spawn()
        .unwrap();
    let mut request = accept_request(&listener, &mut child);
    request.set_nonblocking(false).unwrap();
    let _ = request.read(&mut [0; 64 * 1024]).unwrap();
    request
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        )
        .unwrap();
    // Far more than a pipe holds, and nothing reads the child's stdout.
    let text = "x".repeat(1024);
    let chunk = serde_json::json!({
        "id": "c", "object": "chat.completion.chunk", "model": "m",
        "choices": [{"index": 0, "delta": {"content": text}}]
    });
    for _ in 0..1024 {
        write!(request, "data: {chunk}\n\n").unwrap();
    }
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        child.try_wait().unwrap().is_none(),
        "the turn is still open"
    );
    signal(&child, "-TERM");
    let status = wait_within(&mut child, Duration::from_secs(20));
    assert_eq!(status.code(), Some(1));
}

const DEFAULT_MODEL: &str = "# mine\nmodel = \"roder/codex/gpt-6-sol\"\nreasoning = \"high\"\n";

#[test]
fn a_run_on_another_model_leaves_the_default_alone() {
    let env = Env::new();
    let config = env.path("home/config.toml");
    std::fs::write(&config, DEFAULT_MODEL).unwrap();
    env.thread("a", &["--model", "roder/mock/mock", "hi"]);
    env.thread(
        "a",
        &["resume", "--last", "--model", "roder/mock/mock", "again"],
    );
    assert_eq!(std::fs::read_to_string(&config).unwrap(), DEFAULT_MODEL);
}

#[test]
fn a_model_that_cannot_be_used_fails_instead_of_running_another() {
    let env = Env::new();
    let config = env.path("home/config.toml");
    std::fs::write(&config, DEFAULT_MODEL).unwrap();
    for (model, reason) in [
        ("roder/nope/thing", "unknown provider \"nope\""),
        (
            "roder/openai/gpt-6-sol",
            "provider \"openai\" has no credentials",
        ),
    ] {
        let output = env
            .command("a", &["--model", model, "hi"])
            .env_remove("OPENAI_API_KEY")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{model}");
        assert!(output.stdout.is_empty(), "{model}");
        let errors = stderr(&output);
        assert!(errors.contains(&format!("--model {model}")), "{errors}");
        assert!(errors.contains(reason), "{errors}");
    }
    assert!(!env.has_threads());
    assert_eq!(std::fs::read_to_string(&config).unwrap(), DEFAULT_MODEL);
}

#[test]
fn an_unusable_default_is_not_rewritten_by_a_run() {
    let env = Env::new();
    let config = env.path("home/config.toml");
    let unknown = "model = \"roder/nope/thing\"\n";
    std::fs::write(&config, unknown).unwrap();
    // The Codex fallback has no sign-in here, so the turn itself may fail.
    let output = env.run("a", &["hi"]);
    assert!(stderr(&output).contains("\"nope\" is not registered"));
    assert_eq!(std::fs::read_to_string(&config).unwrap(), unknown);
}
