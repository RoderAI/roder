use super::*;
use crate::app::state::ProjectRoot;

#[tokio::test]
async fn flash_system_appearance_follows_pairs_and_preserves_preview() {
    let (mut surface, _port) = NativeSurface::new();
    let mut app = test_app();
    let dir = tempfile::tempdir().unwrap();
    app.project = ProjectRoot::Local(dir.path().display().to_string());
    for (dark, expected) in [(false, "light"), (true, "default")] {
        app.handle_native_command(NativeInput::SystemAppearance { dark }, &mut surface)
            .await;
        assert_eq!(app.active_theme_id.as_deref(), Some(expected));
    }
    for (dark_id, light_id) in [
        ("github-dark", "github-light"),
        ("tokyo-night", "tokyo-night-light"),
        ("dracula", "dracula-light"),
    ] {
        app.handle_native_command(NativeInput::SetTheme(dark_id.into()), &mut surface)
            .await;
        app.handle_native_command(NativeInput::SystemAppearance { dark: false }, &mut surface)
            .await;
        assert_eq!(app.active_theme_id.as_deref(), Some(light_id));
        app.handle_native_command(
            NativeInput::PreviewTheme(Some("focus".into())),
            &mut surface,
        )
        .await;
        app.handle_native_command(NativeInput::SystemAppearance { dark: true }, &mut surface)
            .await;
        assert_eq!(app.active_theme_id.as_deref(), Some("focus"));
        app.handle_native_command(NativeInput::PreviewTheme(None), &mut surface)
            .await;
        assert_eq!(app.active_theme_id.as_deref(), Some(dark_id));
    }
}

#[tokio::test]
async fn flash_preview_restores_the_original_palette_until_committed() {
    let (mut surface, _port) = NativeSurface::new();
    let mut app = test_app();
    let dir = tempfile::tempdir().unwrap();
    let themes = dir.path().join(".roder/themes");
    std::fs::create_dir_all(&themes).unwrap();
    app.project = ProjectRoot::Local(dir.path().display().to_string());
    for (name, color) in [("first", "#112233"), ("second", "#ffeedd")] {
        std::fs::write(
            themes.join(format!("{name}.css")),
            format!(":root {{ background: {color}; }}"),
        )
        .unwrap();
    }
    let before = app.native_view_state();
    for id in ["first", "second"] {
        app.handle_native_command(NativeInput::PreviewTheme(Some(id.into())), &mut surface)
            .await;
        assert_eq!(app.native_view_state().theme_id.as_deref(), Some(id));
    }
    assert_eq!(
        app.native_view_state().background,
        Some(Color::Rgb(255, 238, 221))
    );
    app.handle_native_command(NativeInput::PreviewTheme(None), &mut surface)
        .await;
    let restored = app.native_view_state();
    assert_eq!(restored.theme_id, before.theme_id);
    assert_eq!(restored.background, before.background);
    app.handle_native_command(
        NativeInput::PreviewTheme(Some("first".into())),
        &mut surface,
    )
    .await;
    app.handle_native_command(NativeInput::SetTheme("second".into()), &mut surface)
        .await;
    app.handle_native_command(
        NativeInput::PreviewTheme(Some("first".into())),
        &mut surface,
    )
    .await;
    std::fs::remove_file(themes.join("second.css")).unwrap();
    app.handle_native_command(NativeInput::PreviewTheme(None), &mut surface)
        .await;
    let restored = app.native_view_state();
    assert_eq!(restored.theme_id.as_deref(), Some("second"));
    assert_eq!(restored.background, Some(Color::Rgb(255, 238, 221)));
}

#[tokio::test]
async fn flash_theme_change_preserves_the_draft_and_uses_each_projects_stylesheet() {
    let (mut surface, _port) = NativeSurface::new();
    for (value, expected) in [
        ("#ffeedd", Color::Rgb(255, 238, 221)),
        ("#112233", Color::Rgb(17, 34, 51)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let themes = dir.path().join(".roder/themes");
        std::fs::create_dir_all(&themes).unwrap();
        std::fs::write(
            themes.join("test-local.css"),
            format!(":root {{ background: {value}; }}"),
        )
        .unwrap();
        let mut app = test_app();
        app.project = ProjectRoot::Local(dir.path().display().to_string());
        app.composer.insert_str("Keep this draft");
        app.composer.select_all();
        app.active_turn_id = Some("busy".into());
        let before = app.native_view_state();
        app.handle_native_command(NativeInput::SetTheme("test-local".into()), &mut surface)
            .await;
        let frame = app.native_view_state();
        assert_eq!(frame.theme_id.as_deref(), Some("test-local"));
        assert_eq!(frame.background, Some(expected));
        assert_eq!(frame.composer, before.composer);
        assert_eq!(frame.selection, before.selection);
        assert_eq!(frame.cursor, before.cursor);
        assert_eq!(frame.active_turn, before.active_turn);
        assert!(frame.messages.is_empty());
        app.handle_native_command(
            NativeInput::SetTheme("missing-theme-in-another-project".into()),
            &mut surface,
        )
        .await;
        assert_eq!(app.native_view_state().background, Some(expected));
    }
}

#[tokio::test]
async fn flash_project_files_and_images_use_the_local_root() {
    let original = std::env::current_dir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("only-in-this-project.png");
    std::fs::write(&image, b"fixture").unwrap();
    let mut app = test_app();
    app.project = ProjectRoot::Local(dir.path().display().to_string());
    assert_eq!(app.project_cwd(), dir.path().to_str());
    assert!(app.native_view_state().remote_workspace.is_none());
    assert!(
        app.project
            .theme_directories()
            .contains(&dir.path().join(".roder/themes"))
    );
    app.composer.insert_str("@only-in-this-project");
    app.update_mention_popup(true).await;
    assert_eq!(
        app.native_view_state().mentions[0].0,
        "@only-in-this-project.png"
    );
    app.handle_paste("only-in-this-project.png".into());
    assert_eq!(app.image_attachments[0].path(), Some(image.as_path()));
    assert_eq!(std::env::current_dir().unwrap(), original);
}

#[tokio::test]
async fn flash_project_skills_follow_the_resumed_workspace() {
    let client = RecordingClient::new();
    let server = Arc::new(AppServer::new(Arc::new(Runtime::fake().unwrap())));
    let mut app = test_app_with_client(client.clone(), server);
    app.project = ProjectRoot::Local("/work/project".into());
    let mut thread = test_thread_with_items("saved", vec![]);
    thread.cwd = "/work/project".into();
    thread.workspace_id = Some("workspace".into());
    thread.root_id = Some("primary".into());
    app.apply_thread(thread);
    let _ = app.skills_list().await;
    let request = client.next_request().await;
    assert_eq!(request.method, "skills/list");
    let params = request.params.unwrap();
    assert_eq!(params["cwd"], "/work/project");
    assert_eq!(params["workspaceId"], "workspace");
    assert_eq!(params["rootId"], "primary");
}

#[test]
fn flash_project_does_not_resolve_ssh_files_on_the_local_machine() {
    let project = ProjectRoot::Ssh("/work/remote".into());
    assert!(project.local_dir().is_none());
    assert_eq!(project.ssh_path(), Some("/work/remote"));
    assert!(image_attachments_from_paste("./shared.png", project.local_dir().as_deref()).is_none());
}
