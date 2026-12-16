//! Shared window-manager behavior on Linux and Windows.
use super::{Display, egui, pin_window, work_area};
use snip2pin::i18n::{Message, Text};

pub fn selection_pixel_step(_: &snip2pin::capture::Snapshot) -> [u32; 2] {
    [1, 1]
}

pub fn request_capture_permission() -> bool {
    true
}

pub fn open_capture_settings() -> Result<(), Message> {
    Err(Text::NoSettingsEntry.into())
}

/// Prepare a user-requested relaunch; the caller runs it after the app has
/// dropped all native windows and global shortcuts. No waiting or polling.
pub fn relaunch_command() -> Result<std::process::Command, Message> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    Ok(std::process::Command::new(executable))
}

pub(super) fn work_areas(displays: &[Display], bounds: Vec<egui::Rect>) -> Vec<egui::Rect> {
    work_area::read_many(displays)
        .into_iter()
        .zip(bounds)
        .map(|(area, bounds)| area.unwrap_or(bounds))
        .collect()
}

pub(super) fn update_icon(_: snip2pin::icon::Variant) -> Result<(), Message> {
    Ok(())
}

pub fn prepare_floating_windows() -> Result<(), Message> {
    Ok(())
}

pub fn prepare_screen_layers() -> Result<(), Message> {
    pin_window::raise_selection()
}
