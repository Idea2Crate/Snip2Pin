//! The virtual desktop composites hints outside the child viewport.
use eframe::egui;
use snip2pin::ui::tooltip;

pub(super) struct Desktop;

impl tooltip::Host for Desktop {
    fn show(&self, response: &egui::Response, text: String) {
        idea2crate_virtual_desktop::desktop::tooltip(response, text);
    }
}
