use egui::{Rect, pos2, vec2};
use snip2pin::pin::{ClipboardPlacement, PasteArea};

const IMAGE_PIXELS: [usize; 2] = [80, 60];

fn area() -> PasteArea {
    PasteArea {
        bounds: Rect::from_min_size(pos2(-500.0, -200.0), vec2(1200.0, 900.0)),
        pixels_per_unit: 1.0,
        units_per_point: 1.0,
    }
}

#[test]
fn copies_keep_observed_size_and_cascade_near_the_copy_time_position() {
    let source = Rect::from_min_size(pos2(-180.0, 50.0), vec2(240.0, 120.0));
    let mut placement = ClipboardPlacement::from_copy(Some(source), false);
    let (_, first) = placement.paste(IMAGE_PIXELS, &[area()], 0).unwrap();
    let (_, second) = placement.paste(IMAGE_PIXELS, &[area()], 0).unwrap();
    assert_eq!(first, source.translate(vec2(16.0, 16.0)));
    assert_eq!(second, source.translate(vec2(32.0, 32.0)));
}

#[test]
fn a_cut_returns_to_its_original_position_then_repeated_pastes_cascade() {
    let source = Rect::from_min_size(pos2(-180.0, 50.0), vec2(240.0, 120.0));
    let mut placement = ClipboardPlacement::from_copy(Some(source), true);
    assert_eq!(
        placement.paste(IMAGE_PIXELS, &[area()], 0).unwrap().1,
        source
    );
    assert_eq!(
        placement.paste(IMAGE_PIXELS, &[area()], 0).unwrap().1,
        source.translate(vec2(16.0, 16.0))
    );
}

#[test]
fn unknown_clipboard_origins_use_the_current_screen() {
    let mut placement = ClipboardPlacement::from_copy(None, false);
    let mut target = area();
    target.bounds = target.bounds.translate(vec2(1400.0, 0.0));
    target.pixels_per_unit = 2.0;
    let expected = Rect::from_center_size(target.bounds.center(), vec2(40.0, 30.0));
    let areas = [area(), target];
    assert_eq!(
        placement.paste(IMAGE_PIXELS, &areas, 1),
        Some((1, expected))
    );
    assert_eq!(
        placement.paste(IMAGE_PIXELS, &areas, 0),
        Some((1, expected.translate(vec2(16.0, 16.0))))
    );
}

#[test]
fn source_monitor_beats_pointer_monitor_and_cascade_scales_with_density() {
    for density in [1.0, 1.25, 1.5, 2.0] {
        let left = area();
        let right = PasteArea {
            bounds: Rect::from_min_size(pos2(900.0, -200.0), vec2(1200.0, 900.0)),
            pixels_per_unit: 1.0,
            units_per_point: density,
        };
        let source = Rect::from_min_size(pos2(1000.0, 0.0), vec2(240.0, 120.0));
        let mut placement = ClipboardPlacement::from_copy(Some(source), false);
        let (selected, pasted) = placement.paste(IMAGE_PIXELS, &[left, right], 0).unwrap();
        assert_eq!(selected, 1);
        assert_eq!(pasted, source.translate(vec2(16.0, 16.0) * density));
    }
}

#[test]
fn right_bottom_edges_cascade_inward_and_removed_displays_fit_the_remaining_work_area() {
    let target = area();
    let source = Rect::from_min_size(target.bounds.max - vec2(240.0, 120.0), vec2(240.0, 120.0));
    let mut placement = ClipboardPlacement::from_copy(Some(source), false);
    assert_eq!(
        placement.paste(IMAGE_PIXELS, &[area()], 0).unwrap().1,
        source.translate(vec2(-16.0, -16.0))
    );
    let offscreen = Rect::from_min_size(pos2(5000.0, -3000.0), vec2(2400.0, 1200.0));
    let mut placement = ClipboardPlacement::from_copy(Some(offscreen), true);
    let (_, pasted) = placement.paste(IMAGE_PIXELS, &[area()], 0).unwrap();
    assert!(target.bounds.contains_rect(pasted));
    assert_eq!(pasted.aspect_ratio(), offscreen.aspect_ratio());
    assert!(placement.paste(IMAGE_PIXELS, &[], 0).is_none());
}

#[test]
fn nearly_full_screen_copies_use_the_available_offsets_before_repeating() {
    let target = area();
    // Each axis has one position on either side of the original.
    let source = target.bounds.shrink(9.0);
    let mut placement = ClipboardPlacement::from_copy(Some(source), false);
    let mut copies = vec![source];
    for _ in 0..8 {
        let pasted = placement.paste(IMAGE_PIXELS, &[area()], 0).unwrap().1;
        assert!(target.bounds.contains_rect(pasted));
        assert_eq!(pasted.size(), source.size());
        assert!(!copies.contains(&pasted), "a copy repeats at {pasted:?}");
        copies.push(pasted);
    }
    assert_eq!(
        placement.paste(IMAGE_PIXELS, &[area()], 0).unwrap().1,
        copies[1]
    );
}
