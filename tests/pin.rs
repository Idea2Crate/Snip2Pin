use eframe::egui;
use snip2pin::pin::{DesktopUnits, Zoom, moved_origin, zoom_rect, zoom_size};

#[test]
fn viewport_coordinate_conversion_keeps_native_and_capture_units_distinct() {
    assert_eq!(DesktopUnits::Points.coordinate_ratio(2.0, 1.25, 3.0), 0.8);
    assert_eq!(
        DesktopUnits::Pixels.coordinate_ratio(2.0, 1.25, 3.0),
        2.0 / 3.0
    );
}

#[test]
fn keyboard_zoom_preserves_aspect_without_an_application_minimum() {
    for scale in [1.0_f32, 1.25, 1.5, 2.0, 3.0] {
        for pixels in [
            [1, 1],
            [1, 120],
            [120, 1],
            [2, 2],
            [2, 120],
            [3, 7],
            [400, 300],
        ] {
            let original = egui::vec2(pixels[0] as f32, pixels[1] as f32);
            let step = scale.recip();
            let current = original / scale;
            let scale = DesktopUnits::Pixels.window_scale(scale);
            let grown = zoom_size(current, pixels, scale, Zoom::In).expect("valid zoom in");
            assert!(grown.min_elem() + f32::EPSILON >= current.min_elem() + step);
            let factors = grown / current;
            assert!((factors.x - factors.y).abs() <= f32::EPSILON * factors.max_elem());
            let shrunk = zoom_size(current, pixels, scale, Zoom::Out).expect("valid zoom out");
            assert!(shrunk.min_elem() < current.min_elem());
            let factors = shrunk / current;
            assert!((factors.x - factors.y).abs() <= f32::EPSILON * factors.max_elem());
            assert_eq!(
                zoom_size(grown, pixels, scale, Zoom::Original),
                Some(current)
            );
            let mut repeatedly_shrunk = grown;
            for _ in 0..60 {
                repeatedly_shrunk = zoom_size(repeatedly_shrunk, pixels, scale, Zoom::Scale(0.8))
                    .expect("repeated shrink stays finite");
            }
            assert!(repeatedly_shrunk.min_elem() > 0.0 && repeatedly_shrunk.min_elem() < 1.0);
        }
    }
}

#[test]
fn keyboard_zoom_uses_the_native_size_quantum_on_a_retina_display() {
    let current = egui::vec2(1.0, 80.0);
    for (units, expected_short_edge) in [(DesktopUnits::Points, 2.0), (DesktopUnits::Pixels, 1.5)] {
        let scale = units.window_scale(2.0);
        let grown = zoom_size(current, [2, 160], scale, Zoom::In).expect("retina zoom in");
        assert_eq!(grown.x, expected_short_edge);
        assert_eq!(grown.y / grown.x, current.y / current.x);
        assert_eq!(
            zoom_size(current, [1, 120], scale, Zoom::Original),
            Some(egui::vec2(0.5, 60.0)),
            "restoring a tiny original must not impose an application minimum"
        );
    }
}

#[test]
fn keyboard_zoom_rejects_invalid_or_overflowing_geometry() {
    let normal_scale = DesktopUnits::Pixels.window_scale(1.0);
    for command in [Zoom::In, Zoom::Out, Zoom::Original, Zoom::Scale(1.25)] {
        for current in [
            egui::vec2(0.0, 1.0),
            egui::vec2(-1.0, 2.0),
            egui::vec2(f32::NAN, 1.0),
            egui::vec2(1.0, f32::INFINITY),
        ] {
            assert_eq!(zoom_size(current, [1, 1], normal_scale, command), None);
        }
        for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                zoom_size(
                    egui::Vec2::splat(1.0),
                    [1, 1],
                    DesktopUnits::Pixels.window_scale(scale),
                    command
                ),
                None
            );
        }
        for pixels in [[0, 1], [1, 0]] {
            assert_eq!(
                zoom_size(egui::Vec2::splat(1.0), pixels, normal_scale, command),
                None
            );
        }
    }
    assert_eq!(
        zoom_size(egui::Vec2::splat(f32::MAX), [1, 1], normal_scale, Zoom::In),
        None
    );
    for factor in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            zoom_size(
                egui::vec2(100.0, 60.0),
                [100, 60],
                normal_scale,
                Zoom::Scale(factor)
            ),
            None
        );
    }
}

#[test]
fn keyboard_movement_steps_use_native_units_at_each_display_scale() {
    let origin = egui::pos2(-310.0, 50.0);
    for scale in [1.0_f32, 1.25, 1.5, 2.0, 3.0] {
        for (units, step) in [
            (DesktopUnits::Points, 1.0),
            (DesktopUnits::Pixels, scale.recip()),
        ] {
            let scale = units.window_scale(scale);
            for steps in [[-1, 0], [1, 0], [0, -1], [0, 1], [-3, 2]] {
                let expected = origin + egui::vec2(steps[0] as f32, steps[1] as f32) * step;
                assert_eq!(moved_origin(origin, steps, scale), Some(expected));
            }
            assert_eq!(moved_origin(origin, [0, 0], scale), None);
        }
    }
}

#[test]
fn keyboard_movement_skips_invalid_or_unchanged_positions() {
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            moved_origin(
                egui::Pos2::ZERO,
                [1, -1],
                DesktopUnits::Pixels.window_scale(scale)
            ),
            None
        );
    }
    let scale = DesktopUnits::Pixels.window_scale(1.0);
    for origin in [egui::pos2(f32::NAN, 0.0), egui::pos2(f32::MAX, 0.0)] {
        assert_eq!(moved_origin(origin, [1, 0], scale), None);
    }
}

#[test]
fn gesture_zoom_keeps_the_image_point_fixed_after_native_size_quantization() {
    for scale in [1.0, 1.25, 2.0, 3.0] {
        for (units, desktop_scale) in [(DesktopUnits::Points, 1.0), (DesktopUnits::Pixels, scale)] {
            for anchor in [[0.0, 0.0], [1.0, 1.0], [0.5, 0.5], [0.13, 0.71]] {
                let mut rect =
                    egui::Rect::from_min_size(egui::pos2(-1920.0, 37.0), egui::vec2(301.0, 203.0));
                let point = rect.min + rect.size() * egui::Vec2::from(anchor);
                let screen_point = point * desktop_scale;
                for factor in [1.25, 0.8, 0.5, 2.0, 1.01] {
                    rect = zoom_rect(
                        rect,
                        [602, 406],
                        units.window_scale(scale),
                        &[Zoom::At {
                            factor,
                            anchor: snip2pin::pin::ZoomAnchor {
                                fraction: anchor,
                                screen: Some(screen_point.into()),
                            },
                        }],
                    )
                    .expect("valid anchored bounds");
                    let actual = rect.min + rect.size() * egui::Vec2::from(anchor);
                    assert!(
                        (actual - point).abs().max_elem() < 0.001,
                        "scale={scale} anchor={anchor:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn crop_history_maps_observed_bounds_in_both_directions_with_current_orientation() {
    use snip2pin::pin::{CropChange, Orientation};
    let from = egui::Rect::from_min_max(egui::pos2(4.0, 2.0), egui::pos2(20.0, 14.0));
    let to = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(32.0, 24.0));
    let undo = CropChange::new(from, to).unwrap();
    let redo = CropChange::new(to, from).unwrap();
    for scale in [1.0, 1.25, 2.0] {
        let scale = DesktopUnits::Pixels.window_scale(scale);
        for horizontal in [false, true] {
            for vertical in [false, true] {
                let orientation = Orientation {
                    horizontal,
                    vertical,
                };
                let observed =
                    egui::Rect::from_min_size(egui::pos2(-453.0, 171.0), egui::vec2(210.0, 87.0));
                let restored = zoom_rect(
                    observed,
                    [16, 12],
                    scale,
                    &[Zoom::Crop {
                        change: undo,
                        orientation,
                    }],
                )
                .unwrap();
                assert_eq!(restored.size(), observed.size() * 2.0);
                let offset = egui::vec2(
                    if horizontal { 157.5 } else { 52.5 },
                    if vertical { 72.5 } else { 14.5 },
                );
                assert_eq!(restored.min, observed.min - offset);
                let redone = zoom_rect(
                    restored,
                    [32, 24],
                    scale,
                    &[Zoom::Crop {
                        change: redo,
                        orientation,
                    }],
                )
                .unwrap();
                assert_eq!(redone, observed);
                assert_eq!(
                    zoom_size(
                        observed.size(),
                        [16, 12],
                        scale,
                        Zoom::Crop {
                            change: undo,
                            orientation
                        }
                    ),
                    Some(observed.size() * 2.0)
                );
            }
        }
    }
}
