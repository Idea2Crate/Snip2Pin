use std::path::PathBuf;

use objc2_foundation::NSBundle;
use snip2pin::{ocr::model_files::DIRECTORY, pin::OcrError};

pub(super) fn model_directory() -> Result<PathBuf, OcrError> {
    NSBundle::mainBundle()
        .resourceURL()
        .and_then(|url| url.to_file_path())
        .map(|path| path.join(DIRECTORY))
        .ok_or(OcrError::ModelMissing)
}
