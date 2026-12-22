use super::*;
use egui::pos2;
use snip2pin::ocr::model_files;

#[test]
fn closing_pin_during_model_load_releases_source_pixels() {
    let pixels = Arc::new(ColorImage::filled([128, 96], egui::Color32::WHITE));
    let source = Arc::downgrade(&pixels);
    let result = recognize_with_model(&source, &Mutex::new(None), || {
        drop(pixels);
        assert!(
            source.upgrade().is_none(),
            "the model loader keeps no source image alive"
        );
        Err(OcrError::ModelUnavailable)
    });
    assert!(matches!(result, Err(OcrError::ModelUnavailable)));
}

#[test]
fn ocr_recognizes_selectable_text() {
    let image = image::load_from_memory(include_bytes!("../../../tests/fixtures/ocr-sample.png"))
        .unwrap()
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let pixels = Arc::new(ColorImage::from_rgba_unmultiplied(size, image.as_raw()));
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join(model_files::DIRECTORY);
    let source = Arc::downgrade(&pixels);
    let model = Mutex::new(None);
    let missing = || Err(OcrError::ModelMissing);
    assert!(matches!(
        recognize_with_model(&source, &model, missing),
        Err(OcrError::ModelMissing)
    ));
    let text = recognize_with_model(&source, &model, || {
        Engine::read(&directory).map_err(|_| OcrError::ModelUnavailable)
    })
    .expect("retry with the bundled models");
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

    let blank = Arc::new(ColorImage::filled(size, egui::Color32::WHITE));
    let text = recognize_with_model(&Arc::downgrade(&blank), &model, missing)
        .expect("reuse the model on a new pin");
    assert!(text.all_text().is_empty());
}
