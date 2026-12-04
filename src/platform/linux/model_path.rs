use snip2pin::ocr::model_files::{DIRECTORY, SYSTEM_DIRECTORY};
use std::path::{Path, PathBuf};

pub(super) fn installed_directory(executable: &Path) -> PathBuf {
    let beside_executable = executable.with_file_name(DIRECTORY);
    let prefix = executable
        .parent()
        .filter(|bin| bin.ends_with("bin"))
        .and_then(Path::parent);
    match prefix {
        Some(prefix) if !beside_executable.exists() => prefix.join(SYSTEM_DIRECTORY),
        _ => beside_executable,
    }
}
