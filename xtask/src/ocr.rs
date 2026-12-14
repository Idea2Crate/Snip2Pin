use crate::Result;
use serde::Deserialize;
use std::{fs, io::Write, path::Path};

#[path = "../../src/ocr/model_files.rs"]
mod model_files;
pub use model_files::{DIRECTORY, NAMES, SYSTEM_DIRECTORY};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Models {
    source: String,
    detection: Asset,
    recognition: Asset,
    dictionary: Asset,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    sha256: String,
    size: u64,
}

impl Models {
    fn manifest() -> Result<Self> {
        Ok(toml::from_str(include_str!("../../assets/ocr-model.toml"))?)
    }

    fn assets(&self) -> impl Iterator<Item = (&str, &Asset)> {
        NAMES
            .into_iter()
            .zip([&self.detection, &self.recognition, &self.dictionary])
    }
}

impl Asset {
    fn read_verified(&self, path: &Path) -> Result<Vec<u8>> {
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(format!("OCR asset {} must be a regular file", path.display()).into());
        }
        let bytes = fs::read(path)?;
        if bytes.len() as u64 != self.size || crate::package::sha256(&bytes) != self.sha256 {
            return Err(format!(
                "OCR asset {} failed verification. Fetch the pinned files with git lfs pull.",
                path.display()
            )
            .into());
        }
        Ok(bytes)
    }
}

pub fn verify(directory: &Path) -> Result {
    for (name, asset) in Models::manifest()?.assets() {
        asset.read_verified(&directory.join(name))?;
    }
    Ok(())
}

pub fn stage(payload: &Path) -> Result {
    let destination = payload.join(DIRECTORY);
    fs::create_dir_all(&destination)?;
    let source = Path::new("assets").join(DIRECTORY);
    for (name, asset) in Models::manifest()?.assets() {
        let bytes = asset.read_verified(&source.join(name))?;
        fs::write(destination.join(name), bytes)?;
    }
    Ok(())
}

pub fn append_notice(destination: &Path) -> Result {
    let source = Models::manifest()?.source;
    let license = crate::notices::checked_text(
        Path::new("packaging/licenses/PaddleOCR-3.7.0-LICENSE.txt"),
        "3840c5c0c61c294264d2dd77b8777be6ddd90121ef4e0e64abcd22edea581d6e",
    )?;
    let mut file = fs::OpenOptions::new().append(true).open(destination)?;
    writeln!(
        file,
        "\n\n=== PP-OCRv6 Tiny models: Apache-2.0 ===\nPaddleOCR, Copyright (c) 2026 PaddlePaddle Authors.\nFP16 MNN conversion distributed by RustO.\nSource: {source}\n\n{license}",
    )?;
    Ok(())
}
