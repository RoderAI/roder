#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use roder_api::backend::{AgentBackend, AgentBackendSession, BackendEvent, BackendStart};
use roder_api::policy_mode::PolicyMode;
use roder_ext_pi_backend::PiBackend;
use tempfile::TempDir;

fn fixture() -> (TempDir, PiBackend, BackendStart) {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    std::fs::write(workspace.join("workspace-marker"), []).unwrap();
    let program = root.path().join("pi");
    std::fs::write(&program, include_bytes!("fixtures/pi")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let start = BackendStart {
        cwd: workspace,
        model: None,
        resume_thread: None,
        policy_mode: PolicyMode::Default,
    };
    (root, PiBackend::with_program(program), start)
}

async fn next(session: &mut dyn AgentBackendSession) -> BackendEvent {
    tokio::time::timeout(Duration::from_secs(5), session.next_event())
        .await
        .expect("Pi fixture did not emit an event")
        .unwrap()
}

#[tokio::test]
async fn discovers_models_and_streams_through_retries() {
    let (_dir, backend, mut start) = fixture();
    let models = backend.list_models(start.cwd.clone()).await.unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].provider, "example");
    assert_eq!(models[0].id, "initial");
    assert_eq!(models[0].model_ref("pi").to_string(), "pi/example/initial");
    assert!(models[0].is_default);
    assert_eq!(models[0].default_reasoning, "low");
    assert_eq!(
        models[0].reasoning_efforts,
        ["off", "low", "medium", "high"]
    );
    assert_eq!(models[1].provider, "example");
    assert_eq!(models[1].id, "org/alternate");
    assert_eq!(
        models[1].model_ref("pi").to_string(),
        "pi/example/org/alternate"
    );
    assert!(
        models[1]
            .reasoning_efforts
            .iter()
            .any(|level| level == "xhigh")
    );
    start.model = Some(models[1].model_ref("pi").to_string());
    let mut session = backend.connect(start).await.unwrap();
    assert_eq!(session.thread_id(), "pi-test");
    assert_eq!(session.model(), "example/org/alternate");
    for mode in [None, Some(PolicyMode::Default), Some(PolicyMode::AcceptAll)] {
        let error = session
            .send("never forwarded".into(), mode, None, None)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("select Bypass"));
    }
    let turn_id = session
        .send(
            "stream".into(),
            Some(PolicyMode::Bypass),
            None,
            Some("high".into()),
        )
        .await
        .unwrap();
    assert_eq!(session.reasoning(), "high");
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::TurnStarted {
            turn_id: turn_id.clone()
        }
    );
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::Text("Hello".into())
    );
    assert!(
        matches!(next(&mut *session).await, BackendEvent::ToolStarted { label, .. } if label == "bash")
    );
    for delta in ["o", "k"] {
        assert_eq!(
            next(&mut *session).await,
            BackendEvent::ToolOutput {
                id: "tool".into(),
                text: delta.into()
            }
        );
    }
    assert!(matches!(
        next(&mut *session).await,
        BackendEvent::ToolFinished {
            is_error: false,
            ..
        }
    ));
    assert!(matches!(
        next(&mut *session).await,
        BackendEvent::RetryScheduled { attempt: 1, max_attempts: 3, delay_ms: Some(15), details }
            if details.message == "Pi provider retry: throttled [redacted]" && details.redacted
    ));
    let BackendEvent::Usage(usage) = next(&mut *session).await else {
        panic!("expected aggregate usage before completion");
    };
    assert_eq!(
        (
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.total_tokens
        ),
        (11, 3, 14)
    );
    assert_eq!(
        (
            usage.cached_prompt_tokens,
            usage.cache_creation_prompt_tokens,
            usage.context_tokens
        ),
        (3, 1, Some(11))
    );
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::TurnFinished {
            turn_id,
            status: "completed".into()
        }
    );
    assert!(
        session
            .send("never forwarded".into(), None, None, None)
            .await
            .unwrap_err()
            .to_string()
            .contains("select Bypass")
    );
    session.shutdown().await.unwrap();
}

#[tokio::test]
async fn handles_steering_abort_rejected_and_extension_handled_prompts() {
    let (_dir, backend, mut start) = fixture();
    start.policy_mode = PolicyMode::Bypass;
    let mut session = backend.connect(start).await.unwrap();
    assert!(session.steer("stale".into()).await.is_err());
    let waiting = session.send("wait".into(), None, None, None).await.unwrap();
    assert!(
        session
            .send("overlap".into(), None, None, None)
            .await
            .is_err()
    );
    assert_eq!(session.steer("redirect".into()).await.unwrap(), waiting);
    session.interrupt().await.unwrap();
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::TurnStarted {
            turn_id: waiting.clone()
        }
    );
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::TurnFinished {
            turn_id: waiting,
            status: "interrupted".into()
        }
    );
    let rejected = session
        .send("rejected".into(), None, None, None)
        .await
        .unwrap();
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::TurnStarted {
            turn_id: rejected.clone()
        }
    );
    assert!(
        matches!(next(&mut *session).await, BackendEvent::TurnFinished { turn_id, status }
            if turn_id == rejected && status.contains("fixture rejected prompt"))
    );
    let handled = session
        .send("handled".into(), None, None, None)
        .await
        .unwrap();
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::TurnStarted {
            turn_id: handled.clone()
        }
    );
    assert!(
        matches!(next(&mut *session).await, BackendEvent::Question { request_id, questions }
            if request_id == "dialog" && questions[0].options == ["Yes", "No"])
    );
    session.answer("dialog", vec![]).await.unwrap();
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::TurnFinished {
            turn_id: handled,
            status: "completed".into()
        }
    );
    let failed = session
        .send("error".into(), None, None, None)
        .await
        .unwrap();
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::TurnStarted {
            turn_id: failed.clone()
        }
    );
    assert_eq!(
        next(&mut *session).await,
        BackendEvent::TurnFinished {
            turn_id: failed,
            status: "Pi turn failed: retry budget exhausted".into()
        }
    );
    session.archive().await.unwrap();
}
