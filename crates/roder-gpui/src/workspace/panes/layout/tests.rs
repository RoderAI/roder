use super::{Layout, Rect, Side, Split};

fn nested() -> Layout {
    let mut layout = Layout::Leaf(11);
    layout.split(11, 12, Split::Right);
    layout.split(11, 13, Split::Down);
    layout
}

#[test]
fn selecting_a_split_thread_preserves_the_previously_focused_leaf() {
    for direction in [Split::Right, Split::Down] {
        for (requested, expected_focus, expected) in [
            (20, 20, [11, 20, 13, 12]),
            (21, 21, [11, 21, 13, 12]),
            (11, 21, [11, 21, 13, 12]),
            (13, 21, [11, 13, 21, 12]),
        ] {
            let mut layout = nested();
            let focus = layout.split_thread(11, requested, 21, direction);
            assert_eq!(focus, expected_focus);
            layout.replace(11, focus);
            assert_eq!(layout.ids(), expected);
        }
    }
}

#[test]
fn docking_adds_or_moves_a_thread_to_the_chosen_side() {
    for (side, expected) in [
        (Side::Left, [11, 20, 13, 12]),
        (Side::Top, [11, 20, 13, 12]),
        (Side::Right, [11, 13, 20, 12]),
        (Side::Bottom, [11, 13, 20, 12]),
    ] {
        let mut layout = nested();
        assert!(layout.dock(20, 13, side));
        assert_eq!(layout.ids(), expected);
    }
    // A visible thread moves instead of getting a second pane.
    let mut layout = nested();
    assert!(layout.dock(12, 11, Side::Left));
    assert_eq!(layout.ids(), [12, 11, 13]);
    let mut layout = Layout::Leaf(1);
    assert!(!layout.dock(1, 1, Side::Left));
    assert!(!layout.dock(2, 9, Side::Left));
    assert_eq!(layout, Layout::Leaf(1));
    assert!(layout.dock(2, 1, Side::Top));
    let (panes, _) = layout.geometry(100., 107.);
    assert_eq!((panes[0].0, panes[0].1.y), (2, 0.));
    assert_eq!(panes[1].0, 1);
}

#[test]
fn drop_side_follows_the_nearest_edge_of_the_pane() {
    let pane = Rect {
        x: 100.,
        y: 50.,
        width: 400.,
        height: 200.,
    };
    for (x, y, side) in [
        (110., 150., Side::Left),
        (490., 150., Side::Right),
        (300., 60., Side::Top),
        (300., 240., Side::Bottom),
    ] {
        assert_eq!(pane.side(x, y), Some(side));
        let half = pane.half(side);
        assert!(half.side(x, y).is_some());
        assert_eq!(half.width * half.height, 40_000.);
    }
    assert_eq!(pane.side(99., 150.), None);
    assert_eq!(pane.side(300., 250.), None);
}

#[test]
fn replacing_and_closing_only_affects_the_target_leaf() {
    let mut layout = nested();
    layout.replace(13, 12);
    layout.split(12, 11, Split::Down);
    assert_eq!(layout.ids(), [11, 13, 12]);
    layout.replace(13, 14);
    assert!(!layout.contains(13));
    assert_eq!(layout.remove(13), None);
    assert_eq!(layout.remove(12), Some(14));
    assert_eq!(layout.ids(), [11, 14]);
    assert_eq!(layout.remove(11), Some(14));
    assert_eq!(layout.remove(14), None);
    assert_eq!(layout, Layout::Leaf(14));
}

#[test]
fn snapshot_roundtrip_preserves_resizing_and_prunes_unavailable_threads() {
    let mut layout = nested();
    layout.resize(&[], 700., 0., 1100., 900.);
    let snapshot = layout.remap(|id| Some(id - 11)).unwrap();
    let json = serde_json::to_string(&snapshot).unwrap();
    let saved: Layout = serde_json::from_str(&json).unwrap();
    assert_eq!(saved.remap(|index| Some(index + 11)), Some(layout));
    assert_eq!(
        saved
            .remap(|index| (index != 1).then_some(index))
            .unwrap()
            .ids(),
        [0, 2]
    );
    assert_eq!(saved.remap(|_| Some(99)), Some(Layout::Leaf(99)));
    assert_eq!(saved.remap(|_| None), None);
}

#[test]
fn mixed_splits_tile_the_project_without_overlap() {
    let (panes, dividers) = nested().geometry(1007., 607.);
    assert_eq!(
        panes,
        [
            (
                11,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 500.,
                    height: 300.
                }
            ),
            (
                13,
                Rect {
                    x: 0.,
                    y: 307.,
                    width: 500.,
                    height: 300.
                }
            ),
            (
                12,
                Rect {
                    x: 507.,
                    y: 0.,
                    width: 500.,
                    height: 607.
                }
            ),
        ]
    );
    assert_eq!(dividers[0].direction, Split::Right);
    assert!(dividers[0].path.is_empty());
    assert_eq!(
        dividers[0].rect,
        Rect {
            x: 500.,
            y: 0.,
            width: 7.,
            height: 607.
        }
    );
    assert_eq!(dividers[1].direction, Split::Down);
    assert_eq!(dividers[1].path, [false]);
    assert_eq!(
        dividers[1].rect,
        Rect {
            x: 0.,
            y: 300.,
            width: 500.,
            height: 7.
        }
    );
}

#[test]
fn nested_drag_uses_project_coordinates_and_respects_descendant_minima() {
    let mut layout = Layout::Leaf(1);
    layout.split(1, 2, Split::Right);
    layout.split(2, 3, Split::Right);
    layout.resize(&[true], 1162.5, 10., 1507., 800.);
    let (panes, _) = layout.geometry(1507., 800.);
    assert_eq!(panes[0].1.width, 750.);
    assert_eq!(panes[1].1.width, 402.);
    assert_eq!(panes[2].1.width, 341.);
    layout.resize(&[], 2000., 10., 1507., 800.);
    let (panes, _) = layout.geometry(1507., 800.);
    assert_eq!(panes[0].1.width, 853.);
    assert_eq!(panes[1].1.width, 320.);
    assert_eq!(panes[2].1.width, 320.);
    layout.resize(&[], -10., 10., 1507., 800.);
    assert_eq!(layout.geometry(1507., 800.).0[0].1.width, 320.);
}

#[test]
fn shrinking_below_minima_keeps_panes_in_bounds_without_losing_the_old_ratio() {
    let mut layout = nested();
    layout.resize(&[false], 0., 1000., 1007., 607.);
    let normal = layout.geometry(1007., 607.);
    assert_eq!(normal.0[1].1.height, 220.);
    for size in [0., 3., 7., 200., 401.] {
        let (panes, dividers) = layout.geometry(size, size);
        for rect in panes
            .iter()
            .map(|(_, r)| r)
            .chain(dividers.iter().map(|d| &d.rect))
        {
            assert!(rect.width >= 0. && rect.height >= 0.);
            assert!(rect.x + rect.width <= size && rect.y + rect.height <= size);
        }
    }
    assert_eq!(layout.geometry(1007., 607.), normal);
}

#[test]
fn swapping_across_nested_splits_preserves_slots_and_dividers() {
    let mut layout = nested();
    layout.resize(&[], 720., 0., 1100., 900.);
    let original = layout.clone();
    let (mut slots, dividers) = layout.geometry(1100., 900.);
    assert!(!layout.swap(11, 11));
    assert!(!layout.swap(11, 99));
    assert_eq!(layout, original);
    assert!(layout.swap(13, 12));
    slots[1].0 = 12;
    slots[2].0 = 13;
    assert_eq!(layout.geometry(1100., 900.), (slots, dividers));
    assert!(layout.swap(12, 13));
    assert_eq!(layout, original);
}
