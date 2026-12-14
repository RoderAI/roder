use super::*;
use crate::app::tests::{start_test_thread, test_app};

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
