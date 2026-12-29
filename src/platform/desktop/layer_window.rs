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
pub(super) fn input_ready(_: &egui::Ui, _: &mut overlay::Selection, _: bool) -> bool {
    true
}

pub(super) fn show(
    ctx: &egui::Context,
    viewport: ViewportId,
    builder: egui::ViewportBuilder,
    multi_display_capture: bool,
    measuring: bool,
    paint: impl Fn(&mut egui::Ui, egui::ViewportClass) + Send + Sync + 'static,
) {
    let grouped = multi_display_capture && GROUP_MULTI_DISPLAY_CAPTURE;
    // A hidden HWND can miss its redraw. Measure it with the root, then let
    // eframe apply the new bounds and visibility before the next paint.
    let waking = measuring && IDLE_VISIBILITY == Some(false);
    if (grouped || waking) && ctx.input(|i| i.raw.viewports.contains_key(&viewport)) {
        ctx.show_viewport_immediate(viewport, builder, paint);
    } else if grouped {
        // Register new windows before the first grouped paint takes input.
        ctx.show_viewport_deferred(
            viewport,
            builder.with_visible(false).with_mouse_passthrough(true),
            paint,
        );
        Snip2Pin::request_layer_update(ctx);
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

pub(super) fn position_ready(
    ui: &egui::Ui,
    scale_changed: bool,
    bounds: egui::Rect,
    capture: bool,
    isolated: bool,
) -> bool {
    let ctx = ui.ctx();
    let resize = backend::restore_size(capture);
    let error = (ui.max_rect().size() - bounds.size()).abs().max_elem();
    let ready =
        !resize || isolated || error * DESKTOP_UNITS.per_point(ctx.pixels_per_point()) <= 0.5;

    // A retained window can move or resize without changing egui's cached builder.
    // Apply once per scale, then wait for native resize events.
    if scale_changed {
        if resize {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(bounds.size()));
        }
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(bounds.min));
        if !ready && IDLE_VISIBILITY == Some(false) {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        }
    }
    ready
}
