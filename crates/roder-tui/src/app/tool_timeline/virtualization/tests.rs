use super::*;

#[test]
fn timeline_virtualization_layout_maps_variable_height_rows() {
    let layout = VirtualTimelineLayout::from_items([
        VirtualTimelineItem::item(10, 2),
        VirtualTimelineItem::item(11, 5),
        VirtualTimelineItem::item(12, 1),
    ]);

    assert_eq!(layout.total_height(), 8);
    assert_eq!(
        layout.item_at_row(0).map(|item| item.item_index),
        Some(Some(10))
    );
    assert_eq!(
        layout.item_at_row(1).map(|item| item.item_index),
        Some(Some(10))
    );
    assert_eq!(
        layout.item_at_row(2).map(|item| item.item_index),
        Some(Some(11))
    );
    assert_eq!(
        layout.item_at_row(6).map(|item| item.item_index),
        Some(Some(11))
    );
    assert_eq!(
        layout.item_at_row(7).map(|item| item.item_index),
        Some(Some(12))
    );
    assert_eq!(layout.item_at_row(8), None);
}

#[test]
fn timeline_virtualization_layout_overscans_nearby_items_only() {
    let layout = VirtualTimelineLayout::from_items([
        VirtualTimelineItem::item(0, 3),
        VirtualTimelineItem::item(1, 4),
        VirtualTimelineItem::item(2, 6),
        VirtualTimelineItem::item(3, 3),
    ]);

    let visible = layout
        .visible_range(VirtualViewport {
            scroll_offset: 7,
            height: 3,
            overscan_rows: 2,
        })
        .expect("visible range");

    assert_eq!(visible.first_layout_index, 1);
    assert_eq!(visible.last_layout_index, 2);
    assert_eq!(visible.render_start_row, 3);
    assert_eq!(visible.render_end_row, 13);
    assert_eq!(visible.viewport_top, 7);
    assert_eq!(visible.viewport_bottom, 10);
}

#[test]
fn timeline_virtualization_layout_counts_bottom_padding_in_height() {
    let layout = VirtualTimelineLayout::from_items([
        VirtualTimelineItem::item(0, 2),
        VirtualTimelineItem::padding(3),
    ]);

    assert_eq!(layout.total_height(), 5);
    assert_eq!(layout.max_scroll(2), 3);

    let range = layout
        .visible_range(VirtualViewport {
            scroll_offset: 3,
            height: 2,
            overscan_rows: 0,
        })
        .expect("padding remains visible");
    assert_eq!(range.first_layout_index, 1);
    assert_eq!(range.last_layout_index, 1);
    assert_eq!(layout.item(1).map(|item| item.item_index), Some(None));
}

#[test]
fn timeline_virtualization_layout_maps_virtual_hit_rows() {
    let layout = VirtualTimelineLayout::from_items([
        VirtualTimelineItem::item(4, 2),
        VirtualTimelineItem::padding(2),
        VirtualTimelineItem::item(5, 3),
    ]);

    let hit_rows = layout.visible_hit_rows(
        VirtualViewport {
            scroll_offset: 1,
            height: 5,
            overscan_rows: 10,
        },
        10,
    );

    assert_eq!(
        hit_rows,
        vec![
            VirtualHitRow {
                absolute_row: 1,
                viewport_row: 10,
                item_index: 4,
            },
            VirtualHitRow {
                absolute_row: 4,
                viewport_row: 13,
                item_index: 5,
            },
            VirtualHitRow {
                absolute_row: 5,
                viewport_row: 14,
                item_index: 5,
            },
        ]
    );
}

#[test]
fn timeline_virtualization_cache_reuses_same_item_render() {
    let mut cache = VirtualRenderCache::default();
    let input = VirtualRenderInput {
        item_index: 7,
        width: 10,
        theme_revision: 1,
        selected: false,
        expanded: false,
        generation: 0,
        animation_sensitive: false,
        animation_frame: 0,
    };

    let first = cache.get_or_render(input, || vec![Line::raw("hello")]);
    let second = cache.get_or_render(input, || vec![Line::raw("different")]);

    assert!(!first.reused);
    assert!(second.reused);
    assert_eq!(second.render.lines, vec![Line::raw("hello")]);
    assert_eq!(cache.len(), 1);
}

#[test]
fn timeline_virtualization_cache_invalidates_width_expansion_selection_and_content() {
    let mut cache = VirtualRenderCache::default();
    let base = VirtualRenderInput {
        item_index: 1,
        width: 12,
        theme_revision: 1,
        selected: false,
        expanded: false,
        generation: 0,
        animation_sensitive: false,
        animation_frame: 0,
    };

    assert!(!cache.get_or_render(base, || vec![Line::raw("base")]).reused);
    assert!(
        !cache
            .get_or_render(VirtualRenderInput { width: 8, ..base }, || vec![Line::raw(
                "width"
            )])
            .reused
    );
    assert!(
        !cache
            .get_or_render(
                VirtualRenderInput {
                    expanded: true,
                    ..base
                },
                || vec![Line::raw("expanded")]
            )
            .reused
    );
    assert!(
        !cache
            .get_or_render(
                VirtualRenderInput {
                    selected: true,
                    ..base
                },
                || vec![Line::raw("selected")]
            )
            .reused
    );
    assert!(
        !cache
            .get_or_render(
                VirtualRenderInput {
                    generation: 1,
                    ..base
                },
                || vec![Line::raw("updated")]
            )
            .reused
    );
    assert_eq!(cache.len(), 5);
}

#[test]
fn timeline_virtualization_cache_limits_animation_invalidation_to_sensitive_items() {
    let mut cache = VirtualRenderCache::default();
    let static_item = VirtualRenderInput {
        item_index: 1,
        width: 12,
        theme_revision: 1,
        selected: false,
        expanded: false,
        generation: 0,
        animation_sensitive: false,
        animation_frame: 0,
    };
    let animated_item = VirtualRenderInput {
        item_index: 2,
        animation_sensitive: true,
        ..static_item
    };

    assert!(
        !cache
            .get_or_render(static_item, || vec![Line::raw("static")])
            .reused
    );
    assert!(
        cache
            .get_or_render(
                VirtualRenderInput {
                    animation_frame: 1,
                    ..static_item
                },
                || vec![Line::raw("static rerender")]
            )
            .reused
    );
    assert!(
        !cache
            .get_or_render(animated_item, || vec![Line::raw("frame 0")])
            .reused
    );
    assert!(
        !cache
            .get_or_render(
                VirtualRenderInput {
                    animation_frame: 1,
                    ..animated_item
                },
                || vec![Line::raw("frame 1")]
            )
            .reused
    );
}

#[test]
fn timeline_virtualization_cache_records_visual_height() {
    let mut cache = VirtualRenderCache::default();
    let lookup = cache.get_or_render(
        VirtualRenderInput {
            item_index: 3,
            width: 4,
            theme_revision: 1,
            selected: false,
            expanded: false,
            generation: 0,
            animation_sensitive: false,
            animation_frame: 0,
        },
        || vec![Line::raw("abcdef"), Line::raw("")],
    );

    assert_eq!(lookup.render.visual_height, 3);
}
