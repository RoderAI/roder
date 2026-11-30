use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::*;

fn fixture(directory: &Path) -> Session {
    let cli = directory.join("claude");
    fs::write(
        &cli,
        r#"#!/bin/sh
stty -echo
state=$RODER_CLAUDE_TERMINAL_STATE
printf '%s\n' "$@" > "$state/argv"
printf '\033[2J\033[H────────\r\n❯\r\n────────\r\n'
IFS= read -r prompt || exit
printf '\033[2J\033[H────────\r\n❯\r\n────────\r\nesc to interrupt\r\n'
while IFS= read -r correction; do
  printf '%s\n' "$correction" >> "$state/received"
done
"#,
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    let store = Arc::new(Store::new(directory.join("records")));
    let record = Record::new(directory.to_owned(), "sonnet".into());
    let lock = store.lock(record.id).unwrap();
    Session::start(store, record, lock, &cli, PolicyMode::Default).unwrap()
}

async fn wait_until(mut ready: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("timed out waiting for fake Claude PTY");
}

#[tokio::test]
async fn steers_through_the_busy_composer_without_changing_turn_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = fixture(dir.path());
    assert!(session.steer("Idle correction".into()).await.is_err());
    let turn = session
        .send("Initial prompt".into(), None, None, None)
        .await
        .unwrap();
    let _ = session.next_event().await.unwrap(); // TurnStarted
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let frame = session.terminal_frame().await.unwrap();
            if Composer::from_frame(&frame).busy {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    session.requests.insert("trust".into(), Request::Trust);
    assert!(session.steer("Blocked by approval".into()).await.is_err());
    session.requests.clear();
    assert!(session.steer("/model opus".into()).await.is_err());
    assert!(session.steer("Bad\x1b-input".into()).await.is_err());
    assert_eq!(
        session.steer("Use the other file".into()).await.unwrap(),
        turn
    );
    let received = session.pane.state_dir().join("received");
    wait_until(|| fs::read_to_string(&received).as_deref().ok() == Some("Use the other file\n"))
        .await;
    assert!(session.events.iter().any(|event| matches!(
        event,
        BackendEvent::QueuedInputDelivered(message) if message.text == "Use the other file"
    )));
    assert!(
        session
            .select_model(Some("fable".into()), Some("xhigh".into()))
            .await
            .is_err()
    );
    session.shutdown().await.unwrap();
}

#[tokio::test]
async fn applies_an_idle_selection_with_effort_and_resumes_native_context() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = fixture(dir.path());
    let native_id = Uuid::new_v4();
    let transcript_path = dir.path().join("native.jsonl");
    fs::write(&transcript_path, "").unwrap();
    session.record.native = Some(NativeSession {
        session_id: native_id,
        transcript_path,
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        while !session.terminal_frame().await.unwrap().ready_for_turn {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    session
        .select_model(
            Some("claude-code/anthropic/fable".into()),
            Some("xhigh".into()),
        )
        .await
        .unwrap();
    let argv = session.pane.state_dir().join("argv");
    wait_until(|| fs::read_to_string(&argv).is_ok_and(|value| value.contains("--effort=xhigh")))
        .await;
    let args = fs::read_to_string(argv).unwrap();
    assert!(args.contains("--model=fable\n"));
    assert!(args.contains(&format!("--resume\n{native_id}\n")));
    let record = session.store.read(session.record.id).unwrap();
    assert_eq!(record.model, "fable");
    assert_eq!(record.effort.as_deref(), Some("xhigh"));
    session.shutdown().await.unwrap();
}
