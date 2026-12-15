use super::*;
use crate::app::tests::{start_test_thread, test_app};

#[tokio::test]
async fn astra_persistent_is_a_direct_model_choice_only_when_advertised() {
    let mut app = test_app();
    let mut list = request_provider_list(&app.client).await.unwrap();
    list.providers.truncate(1);
    list.routing_options.clear();
    let model = roder_api::models_for_codex(false)
        .into_iter()
        .find(|m| m.id == "gpt-6.3-astra")
        .unwrap();
    for provider in ["codex", "openai"] {
        list.active_provider = provider.into();
        list.providers[0].id = provider.into();
        list.providers[0].models = vec![model.clone(), model.clone()];
        app.provider = provider.into();
        app.model = model.id.clone();
        app.reasoning_effort = "persistent".into();
        app.start_picker("models");
        app.set_native_model_entries(&list);
        assert_eq!(app.palette_entries.len(), 2);
        assert_eq!(app.native_view_state().palette.unwrap().checked.len(), 1);
        app.paste_palette_query("gpt 6.3 astra persistent");
        let matches = app.palette_matches();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].entry.item.title, ASTRA_PERSISTENT);
        let mut action = matches[0].entry.action.clone();
        app.apply_model_effort(&mut action);
        assert!(
            matches!(action, PaletteAction::SwitchModel { model, reasoning: Some(reasoning), .. }
            if model == "gpt-6.3-astra" && reasoning == "persistent")
        );
        app.palette_query.clear();
        let mut base = app.palette_entries[0].action.clone();
        app.apply_model_effort(&mut base);
        assert!(
            matches!(base, PaletteAction::SwitchModel { reasoning: Some(r), .. } if r == "medium")
        );
        list.providers[0].models.truncate(1);
        list.providers[0].models[0]
            .supported_reasoning
            .retain(|r| r.effort != "persistent");
        app.set_native_model_entries(&list);
        assert_eq!(app.palette_entries.len(), 1);
    }
}

#[tokio::test]
async fn terminal_model_search_previews_effort_then_commits_once() {
    let mut app = test_app();
    app.thread_id = start_test_thread(&app).await.thread.id;
    app.composer.insert_str("Draft");
    let mut list = request_provider_list(&app.client).await.unwrap();
    list.providers.retain(|p| p.id == list.active_provider);
    list.routing_options.clear();
    let mut model = roder_api::inference::ModelDescriptor {
        id: "thoughtful".into(),
        name: "Thoughtful".into(),
        context_window: None,
        default_reasoning: Some("medium".into()),
        supported_reasoning: ["low", "medium", "xhigh"]
            .into_iter()
            .map(|effort| ReasoningEffortDescriptor {
                effort: effort.into(),
                description: String::new(),
            })
            .collect(),
    };
    list.providers[0].models = vec![model.clone()];
    model.id = "alpha".into();
    model.name = "Alpha".into();
    list.providers[0].models.push(model);
    app.native_models.catalog = Some((Instant::now(), Arc::new(list)));
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    let original = app.model.clone();
    app.open_model_search().await;
    app.paste_palette_query("MOCK thoughtful XHIGH");
    assert_eq!(app.palette_matches().len(), 1);
    app.handle_palette_key(key(KeyCode::Right), None).await;
    assert_eq!(app.native_models.effort_override, Some(0));
    app.handle_palette_key(key(KeyCode::Esc), None).await;
    assert_eq!(app.model, original);
    assert!(!app.show_palette);

    app.open_model_search().await;
    app.paste_palette_query("thoughtful");
    app.handle_palette_key(key(KeyCode::Right), None).await;
    app.handle_palette_key(key(KeyCode::Enter), None).await;
    assert!(!app.show_palette);
    assert!(!app.show_provider_popup);
    assert_eq!(app.model, "thoughtful");
    assert_eq!(app.reasoning_effort, "xhigh");
    assert_eq!(composer_text(&app.composer), "Draft");
    app.open_model_search().await;
    assert_eq!(app.palette_matches()[0].entry.item.title, "Thoughtful");
}

#[tokio::test]
async fn native_model_choice_survives_slider_dismissal_and_preserves_the_draft() {
    let mut app = test_app();
    app.thread_id = start_test_thread(&app).await.thread.id;
    app.composer.insert_str("Draft");
    let (mut host, _) = NativeSurface::new();
    let mut list = request_provider_list(&app.client).await.unwrap();
    list.providers.retain(|p| p.id == list.active_provider);
    list.routing_options.clear();
    let model = roder_api::inference::ModelDescriptor {
        id: "thoughtful".into(),
        name: "Thoughtful".into(),
        context_window: None,
        default_reasoning: Some("medium".into()),
        supported_reasoning: ["low", "medium", "xhigh"]
            .into_iter()
            .map(|level| ReasoningEffortDescriptor {
                effort: level.into(),
                description: String::new(),
            })
            .collect(),
    };
    list.providers[0].models = vec![model.clone(), model];
    app.start_picker("models");
    app.set_native_model_entries(&list);
    app.handle_input_event_on(Event::Paste("unavailable".into()), Some(&mut host))
        .await;
    assert!(app.palette_matches().is_empty());
    app.handle_native_command(NativeInput::SelectModelQuery(true), &mut host)
        .await;
    app.handle_input_event_on(
        Event::Paste("xhigh MOCK thoughtful".into()),
        Some(&mut host),
    )
    .await;
    let frame = app.native_view_state();
    assert_eq!(frame.composer, "Draft");
    let picker = frame.palette.unwrap();
    assert_eq!(picker.query, "xhigh MOCK thoughtful");
    assert!(!picker.query_selected);
    assert_eq!(picker.entries.len(), 1);
    assert_eq!(picker.entries[0].1.title, "Thoughtful");
    let (source, item) = &picker.entries[0];
    app.handle_native_command(
        NativeInput::Select {
            source: source.clone(),
            id: item.id.clone(),
        },
        &mut host,
    )
    .await;
    let frame = app.native_view_state();
    assert_eq!(frame.composer_picker(), Some("effort"));
    assert_eq!(frame.reasoning_options, ["low", "medium", "xhigh"]);
    assert_eq!(frame.model, "thoughtful");
    app.handle_native_command(NativeInput::ClosePicker, &mut host)
        .await;
    let closed = app.native_view_state();
    assert_eq!(closed.model_label, "Thoughtful");
    assert_eq!(closed.reasoning, "medium");
    assert_eq!(closed.composer, "Draft");
    let read = crate::app::thread_resume::read_thread(&app.client, &app.thread_id)
        .await
        .unwrap();
    assert_eq!(read.thread.unwrap().model, "thoughtful");

    // Reopening the same model from the keyboard preserves a custom effort.
    app.show_native_efforts(
        app.palette_model_option("mock", "thoughtful")
            .unwrap()
            .clone(),
    );
    app.palette_state.select(Some(2));
    app.execute_selected_palette_action(Some(&mut host)).await;
    assert_eq!(app.reasoning_effort, "xhigh");
    app.start_picker("models");
    app.set_native_model_entries(&list);
    app.execute_selected_palette_action(Some(&mut host)).await;
    assert_eq!(app.native_view_state().reasoning, "xhigh");
}
