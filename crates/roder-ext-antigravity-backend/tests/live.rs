//! Explicit opt-in tests: these use the user's real subscription.
use anyhow::Context;
use roder_api::backend::{AgentBackend, BackendEvent, BackendHistoryItem, BackendStart};
use roder_api::policy_mode::PolicyMode;
use roder_api::transcript::{InputImage, UserMessage};
use roder_ext_antigravity_backend::AntigravityBackend;
use std::time::Duration;

/// 64x64 solid red PNG.
const RED_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAS0lEQVR42u3PQQkAAAgAsetfWiP4FgYrsKZeS0BAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEDgsqnc8OJg6Ln3AAAAAElFTkSuQmCC";

#[tokio::test]
#[ignore = "uses authenticated Antigravity subscription; set RODER_LIVE_ANTIGRAVITY=1"]
async fn subscription_prompt_and_cleanup() -> anyhow::Result<()> {
    anyhow::ensure!(
        std::env::var("RODER_LIVE_ANTIGRAVITY").as_deref() == Ok("1"),
        "Set RODER_LIVE_ANTIGRAVITY=1 to opt into subscription inference"
    );
    let cwd = std::env::current_dir()?;
    let backend = AntigravityBackend::default();
    let models = backend.list_models(cwd.clone()).await?;
    anyhow::ensure!(!models.is_empty(), "ACP must discover account models");
    println!("Discovered {} account models", models.len());
    let mut session = backend
        .connect(BackendStart {
            cwd,
            model: std::env::var("RODER_LIVE_ANTIGRAVITY_MODEL").ok(),
            resume_thread: None,
            policy_mode: PolicyMode::Bypass,
        })
        .await?;
    println!("Selected account model: {}", session.model());
    session.send(
        "Do not use tools, read files, or modify anything. Reply with exactly RODER_ANTIGRAVITY_OK."
            .into(), None, None, None,
    ).await?;
    let mut text = String::new();
    tokio::time::timeout(Duration::from_secs(180), async {
        loop {
            match session.next_event().await? {
                BackendEvent::Text(chunk) => text.push_str(&chunk),
                BackendEvent::Approval { request_id, .. } => {
                    session.approve(&request_id, false).await?
                }
                BackendEvent::Question { request_id, .. } => {
                    session.answer(&request_id, vec![]).await?
                }
                BackendEvent::TurnFinished { status, .. } => {
                    anyhow::ensure!(status == "completed", "Live turn failed: {status}");
                    break;
                }
                _ => {}
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    anyhow::ensure!(
        text.contains("RODER_ANTIGRAVITY_OK"),
        "Expected response marker, got {text:?}"
    );
    session
        .send(
            "Do not use tools. Count slowly from 1 to 1000.".into(),
            None,
            None,
            None,
        )
        .await?;
    session.interrupt().await?;
    tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            match session.next_event().await? {
                BackendEvent::TurnFinished { status, .. } => {
                    anyhow::ensure!(
                        status == "interrupted" || status == "completed",
                        "Cancellation failed: {status}"
                    );
                    break;
                }
                BackendEvent::Approval { request_id, .. } => {
                    session.approve(&request_id, false).await?
                }
                _ => {}
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    session.archive().await?;
    println!("Live prompt, cancellation, and process cleanup passed");
    Ok(())
}

#[tokio::test]
#[ignore = "uses authenticated Antigravity subscription; set RODER_LIVE_ANTIGRAVITY=1"]
async fn subscription_model_efforts_and_image_prompt() -> anyhow::Result<()> {
    anyhow::ensure!(
        std::env::var("RODER_LIVE_ANTIGRAVITY").as_deref() == Ok("1"),
        "Set RODER_LIVE_ANTIGRAVITY=1 to opt into subscription inference"
    );
    let cwd = std::env::current_dir()?;
    let backend = AntigravityBackend::default();
    let models = backend.list_models(cwd.clone()).await?;
    for model in &models {
        println!(
            "{} default={:?} efforts={:?}",
            model.id, model.default_reasoning, model.reasoning_efforts
        );
    }
    // Pick a non-default model with thinking levels so the effort comes from
    // its variants rather than the current `thought_level` option.
    let model = models
        .iter()
        .find(|model| !model.is_default && model.reasoning_efforts.len() > 1)
        .context("Antigravity must advertise thinking levels for non-default models")?;
    let effort = model.reasoning_efforts.first().cloned().unwrap_or_default();
    let mut session = backend
        .connect(BackendStart {
            cwd,
            model: None,
            resume_thread: None,
            policy_mode: PolicyMode::Bypass,
        })
        .await?;
    session
        .send_message(
            UserMessage::with_images(
                "Do not use tools. What single colour fills this image? Reply with one lowercase word.",
                vec![InputImage {
                    image_url: format!("data:image/png;base64,{RED_PNG}"),
                }],
            ),
            None,
            Some(model.id.clone()),
            Some(effort.clone()),
        )
        .await?;
    anyhow::ensure!(session.model() == model.id && session.reasoning() == effort);
    let mut text = String::new();
    tokio::time::timeout(Duration::from_secs(180), async {
        loop {
            match session.next_event().await? {
                BackendEvent::Text(chunk) => text.push_str(&chunk),
                BackendEvent::Approval { request_id, .. } => {
                    session.approve(&request_id, false).await?
                }
                BackendEvent::TurnFinished { status, .. } => {
                    anyhow::ensure!(status == "completed", "Live turn failed: {status}");
                    break;
                }
                _ => {}
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    let thread_id = session.thread_id().to_owned();
    session.archive().await?;
    anyhow::ensure!(
        text.to_ascii_lowercase().contains("red"),
        "Expected the image colour, got {text:?}"
    );
    println!("{} at {effort} saw the image: {text:?}", model.id);
    let mut resumed = backend
        .connect(BackendStart {
            cwd: std::env::current_dir()?,
            model: None,
            resume_thread: Some(thread_id),
            policy_mode: PolicyMode::Bypass,
        })
        .await?;
    let restored = resumed
        .snapshot()
        .turns
        .iter()
        .flat_map(|turn| &turn.items)
        .any(|item| {
            matches!(item, BackendHistoryItem::User { images, .. }
                if images.iter().any(|image| image.image_url.starts_with("data:image/png;base64,")))
        });
    resumed.archive().await?;
    anyhow::ensure!(restored, "Reloaded session must restore the uploaded image");
    println!("Reloaded session restored the uploaded image");
    Ok(())
}
