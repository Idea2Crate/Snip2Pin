//! One on-device OCR engine shared by all pins. Only the model location varies.
#[cfg_attr(target_os = "macos", path = "../macos/model_path.rs")]
mod model_path;
#[cfg(test)]
mod tests;

use std::{
    io::ErrorKind,
    sync::{Arc, Mutex, Weak},
};

use egui::ColorImage;
use snip2pin::{
    ocr::Engine,
    pin::{ImageText, OcrError, RecognitionCompletion},
};

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

fn load_model() -> Result<Engine, OcrError> {
    Engine::read(&model_path::model_directory()?).map_err(|error| match error.kind() {
        ErrorKind::NotFound => OcrError::ModelMissing,
        _ => OcrError::ModelUnavailable,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn warm_up() {
    if let Ok(mut model) = ENGINE.lock()
        && model.is_none()
    {
        *model = load_model().ok();
    }
}

pub(crate) fn start(
    source: Weak<ColorImage>,
    completion: RecognitionCompletion,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("Snip2Pin OCR".into())
        .spawn(move || completion.finish(recognize_with_model(&source, &ENGINE, load_model)))
        .map(|_| ())
}

fn recognize_with_model(
    source: &Weak<ColorImage>,
    model: &Mutex<Option<Engine>>,
    load: impl FnOnce() -> Result<Engine, OcrError>,
) -> Result<ImageText, OcrError> {
    // A queued pin can close before or during model loading. Never retain its
    // pixels while waiting for the model.
    if source.strong_count() == 0 {
        return Ok(ImageText::default());
    }
    let mut model = model.lock().map_err(|_| OcrError::ModelUnavailable)?;
    let engine = match &mut *model {
        Some(engine) => engine,
        None => model.insert(load()?),
    };
    let Some(pixels) = source.upgrade() else {
        return Ok(ImageText::default());
    };
    let size = pixels.resolution().map(|side| side as u32);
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
