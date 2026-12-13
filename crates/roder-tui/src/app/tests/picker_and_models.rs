use super::*;

#[test]
fn image_attachment_height_only_allocates_when_images_are_attached() {
    assert_eq!(image_attachment_height(0), 0);
    assert_eq!(image_attachment_height(1), 2);
    assert_eq!(image_attachment_height(3), 4);
    assert_eq!(image_attachment_height(10), 4);
}

#[test]
fn image_attachment_remove_buttons_track_visible_rows() {
    let buttons = image_attachment_remove_buttons(Rect::new(10, 20, 80, 4), 5);

    assert_eq!(
        buttons,
        vec![
            ImageAttachmentRemoveButton {
                index: 2,
                area: Rect::new(87, 21, 3, 1),
            },
            ImageAttachmentRemoveButton {
                index: 3,
                area: Rect::new(87, 22, 3, 1),
            },
            ImageAttachmentRemoveButton {
                index: 4,
                area: Rect::new(87, 23, 3, 1),
            },
        ]
    );
}

#[test]
fn image_attachment_bar_renders_remove_button() {
    let mut app = test_app();
    app.image_attachments
        .push(PromptAttachment::new(PathBuf::from("/tmp/one.png")));
    let backend = TestBackend::new(100, 20);
    let mut terminal = Terminal::new(backend).unwrap();

    terminal.draw(|f| app.render(f)).unwrap();

    assert_eq!(app.last_image_attachment_remove_buttons.len(), 1);
    let buffer = terminal.backend().buffer();
    let rows = (0..buffer.area.height)
        .map(|row| {
            buffer_row_cells(buffer, row)
                .iter()
                .map(|cell| cell.symbol.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rows.contains("[x]"));
}

#[test]
fn clicking_image_attachment_remove_button_detaches_that_image() {
    let mut app = test_app();
    app.image_attachments = vec![
        PromptAttachment::new(PathBuf::from("/tmp/one.png")),
        PromptAttachment::new(PathBuf::from("/tmp/two.png")),
    ];
    app.last_image_attachment_remove_buttons = vec![ImageAttachmentRemoveButton {
        index: 0,
        area: Rect::new(90, 10, 3, 1),
    }];

    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 91,
        row: 10,
        modifiers: KeyModifiers::NONE,
    });

    assert_eq!(app.image_attachments.len(), 1);
    assert_eq!(app.image_attachments[0].label(), "two.png");
    assert!(
        app.events
            .iter()
            .any(|event| event == "detached image one.png")
    );
}

#[test]
fn queued_prompt_height_tracks_visible_rows_and_overflow() {
    assert_eq!(queued_prompt_height(0), 0);
    assert_eq!(queued_prompt_height(1), 2);
    assert_eq!(queued_prompt_height(3), 4);
    assert_eq!(queued_prompt_height(4), 5);
}

#[test]
fn mouse_selection_extracts_text_across_rows() {
    let lines = vec![
        SelectableLine {
            row: 2,
            text: "hello world".to_string(),
        },
        SelectableLine {
            row: 3,
            text: "second line".to_string(),
        },
    ];
    let selection = MouseSelection {
        anchor: SelectionPoint { row: 2, column: 6 },
        cursor: SelectionPoint { row: 3, column: 5 },
        dragging: true,
    };

    assert_eq!(
        selected_text(&lines, &selection).as_deref(),
        Some("world\nsecond")
    );
}

#[test]
fn mouse_selection_normalizes_reverse_drags() {
    let lines = vec![SelectableLine {
        row: 4,
        text: "abcdef".to_string(),
    }];
    let selection = MouseSelection {
        anchor: SelectionPoint { row: 4, column: 4 },
        cursor: SelectionPoint { row: 4, column: 1 },
        dragging: true,
    };

    assert_eq!(selected_text(&lines, &selection).as_deref(), Some("bcde"));
}

#[test]
fn mouse_selection_uses_wrapped_visual_rows() {
    let text = Text::from(Line::raw("abc def ghi jkl mno"));
    let area = Rect::new(0, 5, 7, 4);

    let rows = selectable_lines_from_text(&text, area, 0);

    assert_eq!(
        rows,
        vec![
            SelectableLine {
                row: 5,
                text: "abc def".to_string()
            },
            SelectableLine {
                row: 6,
                text: "ghi jkl".to_string()
            },
            SelectableLine {
                row: 7,
                text: "mno".to_string()
            },
        ]
    );

    let selection = MouseSelection {
        anchor: SelectionPoint { row: 6, column: 4 },
        cursor: SelectionPoint { row: 6, column: 6 },
        dragging: true,
    };
    assert_eq!(selected_text(&rows, &selection).as_deref(), Some("jkl"));
}

#[test]
fn mouse_selection_highlights_wrapped_visual_rows() {
    let text = Text::from(Line::raw("abc def ghi jkl mno"));
    let area = Rect::new(0, 5, 7, 4);
    let theme = Theme::for_dark_background(true);
    let selection = MouseSelection {
        anchor: SelectionPoint { row: 6, column: 4 },
        cursor: SelectionPoint { row: 6, column: 6 },
        dragging: true,
    };

    let highlighted = highlight_selection(text, area, 0, &selection, theme);
    let row = &highlighted.lines[1];

    assert_eq!(row.spans[4].style, theme.selected());
    assert_eq!(row.spans[5].style, theme.selected());
    assert_eq!(row.spans[6].style, theme.selected());
}

#[test]
fn mouse_selection_scroll_uses_visual_rows() {
    let text = Text::from(Line::raw("abc def ghi jkl mno"));
    let area = Rect::new(0, 5, 7, 2);

    let rows = selectable_lines_from_text(&text, area, 2);

    assert_eq!(
        rows,
        vec![SelectableLine {
            row: 5,
            text: "mno".to_string()
        }]
    );
}

#[test]
fn slash_command_menu_height_tracks_visible_matches() {
    let commands = built_in_command_catalog();
    let matches = commands.iter().collect::<Vec<_>>();

    assert_eq!(slash_command_menu_height(None::<&[CommandDescriptor]>), 0);
    assert_eq!(
        slash_command_menu_height(Some(&[] as &[CommandDescriptor])),
        0
    );
    assert_eq!(slash_command_menu_height(Some(&matches[..1])), 2);
    assert_eq!(
        slash_command_menu_height(Some(&matches)),
        1 + MAX_VISIBLE_SLASH_COMMANDS as u16
    );
}

#[test]
fn inline_completion_query_parses_only_leading_at_or_dollar_tokens() {
    assert_eq!(
        inline_completion_query("@src/li").unwrap(),
        InlineCompletionQuery {
            kind: InlineCompletionKind::File,
            term: "src/li"
        }
    );
    assert_eq!(
        inline_completion_query("$rust").unwrap(),
        InlineCompletionQuery {
            kind: InlineCompletionKind::Skill,
            term: "rust"
        }
    );
    assert!(inline_completion_query("look @src/lib.rs").is_none());
    assert!(inline_completion_query("@src/lib.rs extra").is_none());
}

#[test]
fn open_mention_popup_suppresses_legacy_inline_completion_height() {
    let matches = [FileCompletionItem {
        path: "src/lib.rs".to_string(),
    }];

    assert_eq!(
        inline_completion_height_when_mentions_hidden(Some(&matches), false),
        2
    );
    assert_eq!(
        inline_completion_height_when_mentions_hidden(Some(&matches), true),
        0
    );
}

#[test]
fn inline_file_completion_matches_and_inserts_mentions() {
    let mut app = test_app();
    app.file_completion_cache = vec![
        FileCompletionItem {
            path: "src/lib.rs".to_string(),
        },
        FileCompletionItem {
            path: "README.md".to_string(),
        },
    ];
    app.composer.insert_str("@lib");

    let matches = app.inline_completion_matches().unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].insertion_text(), "@src/lib.rs ");
    app.accept_inline_completion(matches[0].clone());
    assert_eq!(composer_text(&app.composer), "@src/lib.rs ");
}

#[test]
fn inline_skill_completion_ignores_disabled_skills() {
    let enabled = skill_descriptor("rust-workspace");
    let mut disabled = skill_descriptor("rust-clippy");
    disabled.activation = SkillActivationState::Disabled;
    let mut app = test_app();
    app.skill_completion_cache = vec![disabled, enabled.clone()];
    app.composer.insert_str("$rust");

    let matches = app.inline_completion_matches().unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].insertion_text(), "$rust-workspace ");
    assert!(matches[0].insertion_text().contains(&enabled.name));
}

#[test]
fn local_skill_completion_fallback_reads_workspace_skills() {
    let skills = local_skill_completion_items(Some(Path::new(".")));

    assert!(
        skills.iter().any(|skill| skill.name == "roder-tmux"),
        "expected workspace skill fallback to include roder-tmux"
    );
}

#[test]
fn slash_command_preview_height_is_collapsed_to_one_line() {
    let commands = built_in_command_catalog();
    assert_eq!(
        slash_command_preview_height(None::<&[CommandDescriptor]>),
        0
    );
    assert_eq!(
        slash_command_preview_height(Some(&[] as &[CommandDescriptor])),
        0
    );
    assert_eq!(slash_command_preview_height(Some(&commands)), 1);
}

#[test]
fn image_paste_detects_absolute_and_escaped_image_paths() {
    #[cfg(windows)]
    let (paste, first, second) = (
        r"C:\tmp\first.png C:\tmp\second\ image.jpg",
        PathBuf::from(r"C:\tmp\first.png"),
        PathBuf::from(r"C:\tmp\second image.jpg"),
    );
    #[cfg(not(windows))]
    let (paste, first, second) = (
        "/tmp/first.png /tmp/second\\ image.jpg",
        PathBuf::from("/tmp/first.png"),
        PathBuf::from("/tmp/second image.jpg"),
    );

    let attachments =
        image_attachments_from_paste(paste, None).expect("expected image attachments");

    assert_eq!(attachments.len(), 2);
    assert_eq!(attachments[0].path(), Some(first.as_path()));
    assert_eq!(attachments[1].path(), Some(second.as_path()));
}

#[test]
fn image_paste_detects_file_uris() {
    #[cfg(windows)]
    let (paste, path) = (
        "file:///C:/tmp/Screen%20Shot.webp",
        PathBuf::from("C:/tmp/Screen Shot.webp"),
    );
    #[cfg(not(windows))]
    let (paste, path) = (
        "file:///tmp/Screen%20Shot.webp",
        PathBuf::from("/tmp/Screen Shot.webp"),
    );

    let attachments = image_attachments_from_paste(paste, None).expect("expected image attachment");

    assert_eq!(attachments[0].path(), Some(path.as_path()));
}

#[test]
fn image_paste_ignores_mixed_text() {
    assert!(image_attachments_from_paste("look at /tmp/image.png please", None).is_none());
}

#[test]
fn prompt_images_are_encoded_as_data_urls() {
    let path = std::env::temp_dir().join(format!(
        "roder-tui-image-attachment-{}.png",
        std::process::id()
    ));
    std::fs::write(&path, b"abc").unwrap();
    let attachments = vec![PromptAttachment::new(path.clone())];

    let images = image_inputs_from_attachments(&attachments).unwrap();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].image_url, "data:image/png;base64,YWJj");
    assert_eq!(
        mime_type_for_image_path(&PathBuf::from("/tmp/diagram.webp")),
        "image/webp"
    );
    assert_eq!(
        transcript_message_with_image_attachments("", &attachments),
        format!(
            "attached image: {}",
            path.file_name().unwrap().to_string_lossy()
        )
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn pending_turn_input_preserves_images_as_input_items() {
    let input = pending_turn_input(
        "what do you see?".to_string(),
        vec![InputImage {
            image_url: "data:image/png;base64,YWJj".to_string(),
        }],
    );

    assert_eq!(input.len(), 2);
    assert_eq!(input[0].kind, "text");
    assert_eq!(input[0].text.as_deref(), Some("what do you see?"));
    assert_eq!(input[1].kind, "image");
    assert_eq!(
        input[1].image_url.as_deref(),
        Some("data:image/png;base64,YWJj")
    );
}
