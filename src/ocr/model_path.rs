use snip2pin::ocr::model_files::DIRECTORY;
use std::path::PathBuf;

#[cfg(target_os = "linux")]
#[path = "../platform/linux/model_path.rs"]
mod linux;
#[cfg(target_os = "linux")]
use linux::installed_directory;

pub(super) fn model_directory() -> PathBuf {
    match std::env::current_exe() {
        Ok(executable) => installed_directory(&executable),
        Err(_) => PathBuf::from(DIRECTORY),
    }
}

#[cfg(not(target_os = "linux"))]
fn installed_directory(executable: &std::path::Path) -> PathBuf {
    executable.with_file_name(DIRECTORY)
}
