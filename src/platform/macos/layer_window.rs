use super::*;

const OVERLAY_SIZE_TOLERANCE: f32 = 0.5;

pub(crate) const IDLE_VISIBILITY: Option<bool> = Some(true);

pub(crate) fn position_ready(
    ui: &egui::Ui,
    first: bool,
    position: egui::Pos2,
    size: egui::Vec2,
    _: f32,
    isolated: bool,
) -> bool {
    if first {
        // AppKit can relocate a retained layer when a display is
        // disconnected. An unchanged builder does not restore it
        // after reconnection. Apply this capture's topology once,
        // before waiting for native resize input.
        let zoom = ui.ctx().zoom_factor();
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::InnerSize(size / zoom));
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::OuterPosition(position / zoom));
    }
    if !isolated {
        // Native bounds can change after this frame's input was
        // collected. Wait for the resize event instead of squeezing
        // the whole desktop into a menu-bar-constrained viewport.
        let expected = egui::vec2(size[0], size[1]) / ui.ctx().zoom_factor();
        let actual = ui.max_rect().size();
        if (actual.x - expected.x).abs() > OVERLAY_SIZE_TOLERANCE
            || (actual.y - expected.y).abs() > OVERLAY_SIZE_TOLERANCE
        {
            return false;
        }
    }
    true
}
