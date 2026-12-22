use std::{
    io::ErrorKind,
    sync::{Arc, Mutex, Weak},
};

use egui::ColorImage;
pub use snip2pin::ocr::supports_size;
use snip2pin::{
    ocr,
    pin::{ImageText, OcrError},
};

static ENGINE: Mutex<Option<ocr::Engine>> = Mutex::new(None);

fn load_model() -> Result<ocr::Engine, OcrError> {
    ocr::Engine::read(&super::model_directory()?).map_err(|error| match error.kind() {
        ErrorKind::NotFound => OcrError::ModelMissing,
        _ => OcrError::ModelUnavailable,
    })
}

#[cfg(not(any(target_arch = "wasm32", target_os = "macos")))]
pub fn warm_up() {
    if let Ok(mut model) = ENGINE.lock()
        && model.is_none()
    {
        *model = load_model().ok();
    }
}

pub fn recognize(source: &Weak<ColorImage>) -> Result<ImageText, OcrError> {
    recognize_with_model(source, &ENGINE, load_model)
}

fn recognize_with_model(
    source: &Weak<ColorImage>,
    model: &Mutex<Option<ocr::Engine>>,
    load: impl FnOnce() -> Result<ocr::Engine, OcrError>,
) -> Result<ImageText, OcrError> {
    let Some(size) = source
        .upgrade()
        .map(|pixels| pixels.resolution().map(|side| side as u32))
    else {
        return Ok(ImageText::default());
    };
    if !supports_size(size) {
        // The queue skips these sizes. A direct fallback cannot classify them as blank.
        return Err(OcrError::Image);
    }
    let mut model = model.lock().map_err(|_| OcrError::ModelUnavailable)?;
    if model.is_none() {
        *model = Some(load()?);
    }
    let engine = model.as_mut().expect("model initialized");
    let Some(pixels) = source.upgrade() else {
        return Ok(ImageText::default());
    };
    engine
        .recognize(size, SourcePixels(pixels))
        .map_err(|_| OcrError::Image)
}

struct SourcePixels(Arc<ColorImage>);

impl AsRef<[u8]> for SourcePixels {
    fn as_ref(&self) -> &[u8] {
        self.0.as_raw()
    }
}

#[cfg(test)]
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

#[cfg(test)]
#[test]
fn portable_ocr_recognizes_selectable_text() {
    use super::ocr_tests::{assert_selectable_text, fixture};

    let pixels = Arc::new(fixture());
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join(ocr::model_files::DIRECTORY);
    let text = recognize_with_model(&Arc::downgrade(&pixels), &Mutex::new(None), || {
        ocr::Engine::read(&directory).map_err(|_| OcrError::ModelUnavailable)
    });
    assert_selectable_text(&text.expect("recognize with the model files"));
}
