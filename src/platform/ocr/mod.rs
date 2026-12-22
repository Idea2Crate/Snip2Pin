//! Select the primary OCR engine and the source of the bundled models.
mod portable;

#[cfg(test)]
#[path = "../../app/tests/ocr.rs"]
mod ocr_tests;

#[cfg(target_os = "macos")]
#[path = "../macos/ocr.rs"]
mod vision;
#[cfg(target_os = "macos")]
use vision::model_directory;
#[cfg(target_os = "macos")]
pub(crate) use vision::{recognize, supports_size, warm_up};

#[cfg(not(target_os = "macos"))]
mod model_path;
#[cfg(not(target_os = "macos"))]
use model_path::model_directory;
#[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
pub(crate) use portable::warm_up;
#[cfg(not(target_os = "macos"))]
pub(crate) use portable::{recognize, supports_size};
