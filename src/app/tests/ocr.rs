use egui::{ColorImage, pos2};
use snip2pin::pin::ImageText;

pub(super) fn fixture() -> ColorImage {
    let image = image::load_from_memory(include_bytes!("../../../tests/fixtures/ocr-sample.png"))
        .unwrap()
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, image.as_raw())
}

pub(super) fn assert_selectable_text(text: &ImageText) {
    assert_eq!(
        text.all_text().split_whitespace().collect::<String>(),
        "April26项目计划2026"
    );

    for (start, end, expected) in [
        (pos2(0.09, 0.27), pos2(0.27, 0.27), "April"),
        (pos2(0.09, 0.68), pos2(0.422, 0.68), "项目计划"),
    ] {
        assert!(text.hit(start), "{expected} should be selectable");
        let start = text.cursor(start).unwrap();
        let end = text.cursor(end).unwrap();
        assert_eq!(text.selection_text(start, end).trim(), expected, "{text:?}");
    }
}
