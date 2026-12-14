use roder_durable::{Event, Outcome, Store};

use super::*;

#[tokio::test]
async fn durable_round_routes_leased_tool_to_bound_runner() -> anyhow::Result<()> {
    let sessions = tempfile::tempdir()?;
    let scratch = tempfile::tempdir()?;
    std::fs::write(scratch.path().join("source.txt"), "host-only")?;
    let provider = MockRunnerProvider::default();
    provider
        .state
        .files
        .lock()
        .unwrap()
        .insert("source.txt".into(), b"remote-only".to_vec());
    let runtime = coding_tools_runtime(
        sessions.path().into(),
        scratch.path().into(),
        provider.clone(),
        vec![tool_call_round(&[(
            "read",
            "read_file",
            r#"{"path":"source.txt"}"#,
        )])],
    );
    runtime.set_allow_local_workspaces(false);
    let thread = runtime
        .create_thread_with(mock_runner_thread_request(scratch.path()))
        .await?
        .thread_id;
    let turn = "durable-remote".to_owned();
    let request = runtime
        .prepare_durable_turn(&thread, &turn, "Read the file".into())
        .await?;
    assert!(request.tools.iter().any(|t| t.name == "read_file"));
    let mut store = Store::open(":memory:")?;
    store.start(&turn, request)?;
    for revision in 0..3 {
        let job = store.claim(30)?.unwrap();
        assert_eq!(job.lease.revision, revision);
        let event = runtime
            .execute_durable_effect(&thread, &turn, job.effect)
            .await?;
        match revision {
            0 => assert_eq!(*provider.state.created.lock().unwrap(), 0),
            1 => {
                let Event::Tool {
                    result, is_error, ..
                } = &event
                else {
                    panic!("expected a remote tool result");
                };
                assert!(!is_error, "{result}");
                assert!(result.contains("remote-only"), "{result}");
                assert!(!result.contains("host-only"));
            }
            _ => assert_eq!(*provider.state.created.lock().unwrap(), 1),
        }
        store.complete(&job.lease, event)?;
    }
    assert!(matches!(
        store.status(&turn)?.state.outcome,
        Some(Outcome::Completed { text, .. }) if text == "done"
    ));
    Ok(())
}
