use egui::{Color32, ColorImage};
use snip2pin::pin::Orientation;
use std::sync::Arc;

#[test]
fn mirrored_export_preserves_resolution_alpha_and_the_immutable_source() {
    let colors = vec![
        Color32::RED,
        Color32::GREEN,
        Color32::BLUE,
        Color32::from_rgba_unmultiplied(100, 60, 40, 80),
        Color32::WHITE,
        Color32::BLACK,
    ];
    let source = Arc::new(ColorImage::new([3, 2], colors.clone()));
    for (horizontal, vertical, order) in [
        (false, false, [0, 1, 2, 3, 4, 5]),
        (true, false, [2, 1, 0, 5, 4, 3]),
        (false, true, [3, 4, 5, 0, 1, 2]),
        (true, true, [5, 4, 3, 2, 1, 0]),
    ] {
        let orientation = Orientation {
            horizontal,
            vertical,
        };
        let image = orientation.image(source.clone());
        assert_eq!(image.resolution(), [3, 2]);
        assert_eq!(image.pixels(), &order.map(|i| colors[i]));
        assert_eq!(orientation.image(image), source);
    }
    assert_eq!(source.pixels(), colors);
}
