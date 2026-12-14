use egui::ColorImage;
use snip2pin::pin::{RecognitionBackend, RecognitionCompletion};
use std::sync::Arc;

#[cfg(target_os = "macos")]
use crate::platform::ocr as backend;
#[cfg(not(target_os = "macos"))]
#[path = "portable.rs"]
mod backend;
#[cfg(not(target_os = "macos"))]
#[path = "model_path.rs"]
mod model_path;

#[cfg(not(target_arch = "wasm32"))]
pub(super) use backend::warm_up;

#[derive(Default)]
pub(super) struct Worker {
    #[cfg(test)]
    pub(super) fixture: Option<std::sync::mpsc::Sender<RecognitionCompletion>>,
}

impl RecognitionBackend for Worker {
    fn supports_size(&self, size: [u32; 2]) -> bool {
        #[cfg(test)]
        if self.fixture.is_some() {
            return true;
        }
        backend::supports_size(size)
    }

    fn start(
        &self,
        pixels: &Arc<ColorImage>,
        completion: RecognitionCompletion,
    ) -> std::io::Result<()> {
        #[cfg(test)]
        if let Some(fixture) = &self.fixture {
            return fixture.send(completion).map_err(std::io::Error::other);
        }
        let target = Arc::downgrade(pixels);
        std::thread::Builder::new()
            .name("Snip2Pin OCR".into())
            .spawn(move || completion.finish(backend::recognize(&target)))
            .map(|_| ())
    }
}
