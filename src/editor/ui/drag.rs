//! Toolbar motion uses an observed screen-space pointer and preserves its grab point.
use super::*;
use crate::ui::pointer::drag_cancelled;
use egui::Pos2;

#[derive(Clone, Copy)]
pub struct ToolbarPlacement {
    pub editor: EditorPlacement,
    pub toolbar: Rect,
    pub input_origin: Pos2,
}

pub(super) fn handle(
    ui: &mut egui::Ui,
    id: u64,
    session: &mut Session,
    placement: Option<ToolbarPlacement>,
    events: &dyn Fn(PinAction),
) {
    const DOT_GAP: f32 = 4.0;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(TOOLBAR_HANDLE_WIDTH, BUTTON_SIZE),
        egui::Sense::drag(),
    );
    let label = i18n::locale(ui.ctx()).text(Text::MoveToolbar);
    let response = response
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text(label);
    for x in [-DOT_GAP / 2.0, DOT_GAP / 2.0] {
        for y in [-DOT_GAP, 0.0, DOT_GAP] {
            ui.painter().circle_filled(
                rect.center() + egui::vec2(x, y),
                0.9,
                ui.visuals().weak_text_color(),
            );
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    if ui.ctx().current_pass_index() != 0 {
        return;
    }
    let Some(placement) = placement.filter(|_| ui.is_enabled() && !ui.input(drag_cancelled)) else {
        session.toolbar_grab = None;
        return;
    };
    let screen_position = |point: Pos2| point + placement.input_origin.to_vec2();
    if response.drag_started() {
        session.toolbar_grab = ui
            .input(|input| input.pointer.press_origin())
            .map(|point| screen_position(point) - placement.toolbar.min);
        close_style(ui.ctx(), id, session);
        emit(id, session, Command::Changed, events);
    }
    if response.dragged() || response.drag_stopped() {
        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if let Some((point, grab)) = ui
            .input(|input| input.pointer.interact_pos())
            .zip(session.toolbar_grab)
            && let Some(position) = placement
                .editor
                .constrain_toolbar(placement.toolbar.size(), screen_position(point) - grab)
            && position.distance_sq(placement.toolbar.min) > 0.0
        {
            emit(id, session, Command::PositionToolbar(position), events);
        }
    }
    if response.drag_stopped() || !ui.input(|input| input.focused && input.pointer.primary_down()) {
        session.toolbar_grab = None;
    }
}
