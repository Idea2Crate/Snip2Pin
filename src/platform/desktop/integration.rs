//! Native hooks used by the desktop event loop and pin viewports.
use super::*;

#[cfg_attr(target_os = "macos", path = "../macos/services.rs")]
#[cfg_attr(not(target_os = "macos"), path = "default_services.rs")]
mod backend;

pub(super) use backend::*;

pub(super) type Menu = fn(u64, Locale, bool, bool, &pin::TextRecognition) -> Result<(), Message>;

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(super) const NATIVE_MENU: Option<Menu> = Some(platform::pin_menu::show);
#[cfg(target_os = "linux")]
pub(super) const NATIVE_MENU: Option<Menu> = None;

#[cfg(target_os = "linux")]
pub(super) use platform::{paste_focus_ready, show_pin};

#[cfg(not(target_os = "linux"))]
pub(super) fn paste_focus_ready(_: &egui::Ui) -> bool {
    true
}

#[cfg(not(target_os = "linux"))]
pub(super) fn show_pin(
    ctx: &egui::Context,
    id: ViewportId,
    builder: egui::ViewportBuilder,
    paint: impl Fn(&mut egui::Ui) + Send + Sync + 'static,
) {
    ctx.show_viewport_deferred(id, builder, move |ui, _| paint(ui));
}

#[cfg(target_os = "windows")]
pub(super) use platform::pin_window::prepare_pin;
#[cfg(not(target_os = "windows"))]
pub(super) fn prepare_pin(_: u64) -> Result<(), Message> {
    Ok(())
}

pub(super) fn menu_builder(builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
    // X11 needs a managed popup stacked above the owner, which keeps keyboard focus.
    builder
        .with_window_type(egui::X11WindowType::PopupMenu)
        .with_active(NATIVE_MENU.is_some())
}
