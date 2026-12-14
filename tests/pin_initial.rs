use eframe::egui::{self, Rect};
use snip2pin::{geometry::Placement, pin::initial_image_rect};

#[test]
fn full_screen_image_keeps_its_size() {
    let area = Rect::from_min_size(egui::pos2(0.0, 30.0), egui::vec2(680.0, 420.0));
    let image = initial_image_rect(
        Placement {
            position: area.min.into(),
            size: area.size().into(),
        },
        area,
        1.0,
    );
    assert_eq!(image, area);
}

#[test]
fn tiny_images_keep_their_content_scale_across_dpi_and_zoom() {
    let area = Rect::from_min_size(egui::pos2(80.0, 100.0), egui::vec2(680.0, 420.0));
    for scale in [1.0, 1.5, 2.0] {
        for zoom in [1.0, 1.25, 2.0] {
            let placement = Placement {
                position: [148.0 / scale, 142.0 / scale],
                size: [8.0 * 680.0 / 960.0 / scale, 5.0 * 420.0 / 600.0 / scale],
            };
            let image = initial_image_rect(
                placement,
                Rect::from_min_max(area.min / scale, area.max / scale),
                1.0 / zoom,
            );
            let expected_size = egui::Vec2::from(placement.size) / zoom;
            assert!((image.width() - expected_size.x).abs() < 0.001);
            assert!((image.height() - expected_size.y).abs() < 0.001);
            let expected_position = egui::Pos2::from(placement.position) / zoom;
            assert_eq!(image.min, expected_position);
        }
    }
}

#[test]
fn oversized_images_fit_proportionally_even_when_an_axis_becomes_subpixel() {
    let area = Rect::from_min_size(egui::pos2(-680.0, 30.0), egui::vec2(680.0, 420.0));
    for (size, expected) in [
        ([1360.0, 840.0], egui::vec2(680.0, 420.0)),
        ([2.0, 1050.0], egui::vec2(0.8, 420.0)),
        ([1360.0, 1.0], egui::vec2(680.0, 0.5)),
    ] {
        for ratio in [1.0, 0.8] {
            let placement = Placement {
                position: [-600.0, 100.0],
                size,
            };
            let image = initial_image_rect(placement, area, ratio);
            let scaled_area = Rect::from_min_max(area.min * ratio, area.max * ratio);
            assert!(scaled_area.expand(0.001).contains_rect(image));
            assert!((image.size() - expected * ratio).length() < 0.001);
        }
    }
}

#[test]
fn initial_layout_moves_only_as_far_as_needed_to_fit() {
    let area = Rect::from_min_size(egui::pos2(0.0, 30.0), egui::vec2(680.0, 420.0));
    let image = initial_image_rect(
        Placement {
            position: [640.0, 400.0],
            size: [200.0, 100.0],
        },
        area,
        1.0,
    );
    assert_eq!(image.min, egui::pos2(480.0, 350.0));
    assert_eq!(image.size(), egui::vec2(200.0, 100.0));
}

#[test]
fn initial_fractional_dpi_preserves_position_without_rounding_or_stretching() {
    let area = Rect::from_min_size(egui::pos2(-1000.0, -500.0), egui::vec2(1000.0, 800.0));
    let image = initial_image_rect(
        Placement {
            position: [-700.25, -200.25],
            size: [193.0, 121.0],
        },
        area,
        0.8,
    );
    assert!((image.width() - 193.0 * 0.8).abs() < 0.001);
    assert!((image.height() - 121.0 * 0.8).abs() < 0.001);
    assert_eq!(image.min, egui::pos2(-700.25, -200.25) * 0.8);
}

#[test]
fn one_pixel_images_keep_their_dimensions_and_position() {
    let area = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(680.0, 420.0));
    for size in [[1.0, 1.0], [1.0, 200.0], [300.0, 1.0]] {
        let image = initial_image_rect(
            Placement {
                position: [100.0, 100.0],
                size,
            },
            area,
            1.0,
        );
        assert_eq!(image.size(), egui::Vec2::from(size));
        assert_eq!(image.min, egui::pos2(100.0, 100.0));
    }
}
