use super::*;
use std::path::Path;

#[test]
fn update_command_tracks_the_current_check_and_reload_state() {
    let idle = Phase::Idle.command();
    assert_eq!(idle.title, "Check for Updates…");
    assert!(idle.enabled);

    let checking = Phase::Working(Progress::Checking).command();
    assert_eq!(checking.title, "Checking for Updates…");
    assert!(!checking.enabled);

    for stage in [
        Progress::Downloading(42),
        Progress::Verifying,
        Progress::Installing,
    ] {
        let command = Phase::Working(stage).command();
        assert!(!command.enabled);
        assert_ne!(command.title, checking.title);
    }
    assert_eq!(Progress::Downloading(42).label(), "Downloading Flash · 42%");

    let ready = Phase::Ready(Version::new(1, 2, 3)).command();
    assert_eq!(ready.title, "Reload Flash 1.2.3");
    assert!(ready.enabled);
}

fn fixture(root: &Path) -> Installation {
    let bundle = root.join("Applications/Roder Flash.app");
    let macos = bundle.join("Contents/MacOS");
    fs::create_dir_all(macos).unwrap();
    fs::write(bundle.join(install::EXECUTABLE), "original").unwrap();
    fs::write(
        bundle.join("Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <plist version="1.0"><dict>
            <key>CFBundleIdentifier</key><string>sh.roder.workspace</string>
            <key>CFBundleExecutable</key><string>roder-gpui</string>
            <key>CFBundleVersion</key><string>0.1.10</string>
            <key>CFBundleShortVersionString</key><string>0.1.10</string>
        </dict></plist>"#,
    )
    .unwrap();
    Installation {
        bundle,
        state: root.join("state"),
    }
}

#[test]
fn only_installed_flash_clients_update() {
    let home = Path::new("/Users/example");
    for dir in ["/Applications", "/Users/example/Applications"] {
        let bundle = Path::new(dir).join("Roder Flash.app");
        assert_eq!(
            install::installation(&bundle.join(install::EXECUTABLE), home),
            Some(bundle)
        );
    }
    for path in [
        "/tmp/Roder Flash.app/Contents/MacOS/roder-gpui",
        "/Applications/Roder.app/Contents/MacOS/roder-gpui",
        "/Applications/Roder Flash.app/Contents/MacOS/roder",
        "/Users/else/Applications/Roder Flash.app/Contents/MacOS/roder-gpui",
        "/project/target/debug/roder-gpui",
    ] {
        assert_eq!(install::installation(Path::new(path), home), None);
    }
}

#[tokio::test]
async fn automatic_checks_respect_shared_preferences_cooldown_and_lock() {
    let temp = tempfile::tempdir().unwrap();
    let app = fixture(temp.path());
    assert!(app.automatic());
    app.toggle().unwrap();
    assert!(!app.automatic());
    assert!(matches!(
        app.clone()
            .check(false, watch::channel(Progress::Checking).0)
            .await
            .unwrap(),
        Status::Skipped
    ));
    app.toggle().unwrap();
    assert!(app.automatic());
    fs::write(app.state.join("last-check"), "").unwrap();
    assert!(matches!(
        app.clone()
            .check(false, watch::channel(Progress::Checking).0)
            .await
            .unwrap(),
        Status::Skipped
    ));
    let lock = fs::File::open(app.state.join("update.lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(matches!(
        app.check(true, watch::channel(Progress::Checking).0)
            .await
            .unwrap(),
        Status::Busy
    ));
}

#[test]
fn failed_install_leaves_existing_bundle_intact() {
    let temp = tempfile::tempdir().unwrap();
    let app = fixture(temp.path()).bundle;
    let zip = temp.path().join("update.zip");
    let current = install::version(&app).unwrap();
    let next = Version::new(0, 1, 11);
    fs::write(&zip, "not an archive").unwrap();
    assert!(install::apply(&app, &zip, &current, &next, || {}).is_err());
    fs::remove_file(&zip).unwrap();
    assert!(
        std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&app)
            .arg(&zip)
            .status()
            .unwrap()
            .success()
    );
    assert!(install::apply(&app, &zip, &current, &current, || {}).is_err());
    assert!(install::apply(&app, &zip, &next, &current, || {}).is_err());
    let err = install::apply(&app, &zip, &current, &next, || {}).unwrap_err();
    assert!(err.to_string().contains("signature"), "{err}");
    assert_eq!(
        fs::read(app.join(install::EXECUTABLE)).unwrap(),
        b"original"
    );
    assert_eq!(fs::read_dir(app.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn reload_keeps_configuration_and_does_not_replay_resume_or_recording() {
    let args = [
        "--config-dir",
        "resume",
        "--record-api-transcript",
        "history",
        "resume",
        "old-thread",
        "--model",
        "roder/mock/mock",
        "--record-ui-frames",
        "--record-api-transcript=trace",
        "resume",
        "--mode=bypass",
    ];
    assert_eq!(
        reload_args(args.into_iter().map(str::to_owned)),
        [
            "--config-dir",
            "resume",
            "--model",
            "roder/mock/mock",
            "--mode=bypass"
        ]
    );
}
