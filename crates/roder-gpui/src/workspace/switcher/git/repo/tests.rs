use super::*;
use std::fs;

async fn fixture() -> Result<(tempfile::TempDir, PathBuf)> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("test checkout");
    fs::create_dir(&root)?;
    run(&root, &["init", "-b", "main"]).await?;
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "no-hooks"),
    ] {
        run(&root, &["config", key, value]).await?;
    }
    fs::write(root.join("file"), "base\n")?;
    run(&root, &["add", "file"]).await?;
    run(&root, &["commit", "-m", "base"]).await?;
    run(&root, &["switch", "-c", "feature/Flash"]).await?;
    Ok((tmp, root))
}

#[tokio::test]
async fn switch_checks_dirty_state_and_diff_uses_base() -> Result<()> {
    let (_tmp, root) = fixture().await?;
    let Output::Branches(from, names) =
        execute(root.clone(), Action::Inspect(Operation::Branches)).await?
    else {
        panic!()
    };
    let screen = super::super::Screen::Result(Output::Branches(from.clone(), names));
    assert_eq!(screen.choices("flash").len(), 1);
    let switch = Action::Switch(from.clone(), "main".into());
    fs::write(root.join("new"), "untracked")?;
    assert!(execute(root.clone(), switch.clone()).await.is_err());
    fs::remove_file(root.join("new"))?;
    fs::write(root.join("file"), "modified\n")?;
    assert!(execute(root.clone(), switch.clone()).await.is_err());
    run(&root, &["add", "file"]).await?;
    assert!(execute(root.clone(), switch.clone()).await.is_err());
    let Output::Diff(label, text) =
        execute(root.clone(), Action::Inspect(Operation::Changes)).await?
    else {
        panic!()
    };
    assert!(label.contains("against main") && text.contains("+modified"));
    run(&root, &["commit", "-m", "feature"]).await?;
    assert!(execute(root.clone(), switch).await.is_err());
    let current = Arc::new(head(&root).await?);
    execute(root.clone(), Action::Switch(current, "main".into())).await?;
    assert_eq!(head(&root).await?.branch, "main");
    Ok(())
}

#[tokio::test]
async fn sync_requires_confirmation_and_checks_upstream_again() -> Result<()> {
    let (tmp, root) = fixture().await?;
    assert!(
        execute(root.clone(), Action::Inspect(Operation::Pull))
            .await
            .is_err()
    );
    let remote = tmp.path().join("local.git");
    run(&root, &["init", "--bare", remote.to_str().unwrap()]).await?;
    run(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    )
    .await?;
    run(&root, &["push", "-u", "origin", "HEAD:refs/heads/topic"]).await?;
    let before = head(&root).await?.hash;
    run(&root, &["commit", "--allow-empty", "-m", "ahead"]).await?;
    let Output::Preview(confirm) = execute(root.clone(), Action::Inspect(Operation::Sync)).await?
    else {
        panic!()
    };
    assert!(confirm.title().contains("origin/topic"));
    assert_eq!(run(&remote, &["rev-parse", "topic"]).await?.trim(), before);
    run(&root, &["config", "remote.origin.pushurl", "different"]).await?;
    assert!(
        execute(root.clone(), Action::Confirm(confirm.clone()))
            .await
            .is_err()
    );
    run(&root, &["config", "--unset", "remote.origin.pushurl"]).await?;
    execute(root.clone(), Action::Confirm(confirm)).await?;
    assert_eq!(
        run(&remote, &["rev-parse", "topic"]).await?.trim(),
        head(&root).await?.hash
    );
    Ok(())
}

#[tokio::test]
async fn rebase_preview_does_not_mutate_and_refuses_changed_base() -> Result<()> {
    let (_tmp, root) = fixture().await?;
    let original = head(&root).await?.hash;
    run(&root, &["switch", "main"]).await?;
    run(&root, &["commit", "--allow-empty", "-m", "next"]).await?;
    let next = head(&root).await?.hash;
    run(&root, &["switch", "feature/Flash"]).await?;
    let Output::Preview(confirm) =
        execute(root.clone(), Action::Inspect(Operation::Rebase)).await?
    else {
        panic!()
    };
    assert_eq!(head(&root).await?.hash, original);
    assert!(confirm.title().contains("onto main"));
    run(&root, &["update-ref", "refs/heads/main", &original]).await?;
    assert!(
        execute(root.clone(), Action::Confirm(confirm))
            .await
            .is_err()
    );
    assert_eq!(head(&root).await?.hash, original);
    run(&root, &["update-ref", "refs/heads/main", &next]).await?;
    let confirm = plan(head(&root).await?, Operation::Rebase).await?;
    execute(root.clone(), Action::Confirm(Arc::new(confirm))).await?;
    assert_eq!(head(&root).await?.hash, next);
    Ok(())
}

#[tokio::test]
async fn pull_fast_forwards_but_divergence_blocks_sync() -> Result<()> {
    let (tmp, root) = fixture().await?;
    let remote = tmp.path().join("upstream.git");
    run(&root, &["init", "--bare", remote.to_str().unwrap()]).await?;
    run(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    )
    .await?;
    run(&root, &["push", "-u", "origin", "HEAD:refs/heads/topic"]).await?;
    for (i, operation) in [Operation::Pull, Operation::Sync].into_iter().enumerate() {
        run(&root, &["switch", "main"]).await?;
        run(
            &root,
            &["commit", "--allow-empty", "-m", &format!("remote-{i}")],
        )
        .await?;
        run(&root, &["push", "origin", "HEAD:refs/heads/topic"]).await?;
        let upstream = head(&root).await?.hash;
        run(&root, &["switch", "feature/Flash"]).await?;
        if i == 1 {
            run(&root, &["commit", "--allow-empty", "-m", "local"]).await?;
        }
        let local = head(&root).await?;
        let original = local.hash.clone();
        let confirmed = Arc::new(plan(local, operation).await?);
        let result = execute(root.clone(), Action::Confirm(confirmed)).await;
        if i == 0 {
            result?;
            assert_eq!(head(&root).await?.hash, upstream);
        } else {
            assert!(result.is_err());
            assert_eq!(head(&root).await?.hash, original);
            assert_eq!(
                run(&remote, &["rev-parse", "topic"]).await?.trim(),
                upstream
            );
        }
    }
    Ok(())
}
