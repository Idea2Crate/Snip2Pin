//! How the native compositor presents a capture or a measured hint.
use super::*;

#[cfg_attr(target_os = "windows", path = "../windows/layer_window.rs")]
#[cfg_attr(target_os = "macos", path = "../macos/layer_window.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/layer_window.rs")]
mod backend;
pub(super) use backend::*;

#[cfg(not(target_os = "linux"))]
const GROUP_MULTI_DISPLAY_CAPTURE: bool = false;

#[cfg(not(target_os = "linux"))]
pub(super) fn probe_focus() {}

#[cfg(not(target_os = "linux"))]
pub(super) fn can_focus(_: &egui::Ui) -> bool {
    true
}

pub(super) fn show(
    ctx: &egui::Context,
    viewport: ViewportId,
    builder: egui::ViewportBuilder,
    multi_display_capture: bool,
    paint: impl Fn(&mut egui::Ui, egui::ViewportClass) + Send + Sync + 'static,
) {
    if multi_display_capture && GROUP_MULTI_DISPLAY_CAPTURE {
        ctx.show_viewport_immediate(viewport, builder, paint);
    } else {
        ctx.show_viewport_deferred(viewport, builder, paint);
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) fn capture_areas(_: &BTreeMap<u32, Layer>) -> Option<BTreeMap<u32, egui::Rect>> {
    None
}

#[cfg(not(target_os = "windows"))]
impl LayerPresentation {
    pub(super) fn needs_frame(&self, display: u32) -> bool {
        !self.ready.contains_key(&display)
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) fn bounds(_: bool, display: egui::Rect, _: Option<egui::Rect>) -> Option<egui::Rect> {
    Some(display)
}

#[cfg(not(target_os = "windows"))]
pub(super) fn builder_bounds(
    _: &egui::Context,
    _: ViewportId,
    _: &Display,
    bounds: egui::Rect,
) -> egui::Rect {
    bounds
}

#[cfg(not(target_os = "windows"))]
pub(super) fn hint_rect(local: egui::Rect, viewport: egui::Rect) -> egui::Rect {
    local.intersect(viewport)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn position_ready(
    ui: &egui::Ui,
    first: bool,
    position: egui::Pos2,
    _: egui::Vec2,
    scale: f32,
    _: bool,
) -> bool {
    // Correct position after the window resolves its actual monitor DPI.
    if first {
        let target = position * (scale / ui.ctx().pixels_per_point());
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::OuterPosition(target));
    }
    true
}
