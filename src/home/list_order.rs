//! List presentation order is independent of window stacking and pin storage.
use std::{collections::HashMap, sync::Arc};

use eframe::egui::{self, Pos2, Rect};

use super::{HoverHint, LAUNCHER, Locale, PinEntry, Text};
use crate::ui::pointer::drag_cancelled;

#[derive(Clone, Default)]
struct Order(Vec<u64>);

impl Order {
    fn indices(&mut self, ids: impl Iterator<Item = u64> + Clone) -> Vec<usize> {
        let mut remaining: HashMap<_, _> = ids
            .clone()
            .enumerate()
            .map(|(index, id)| (id, index))
            .collect();
        let mut indices = Vec::with_capacity(remaining.len());
        self.0.retain(|id| {
            let Some(index) = remaining.remove(id) else {
                return false;
            };
            indices.push(index);
            true
        });
        // New captures precede existing rows without resetting their manual order.
        if !remaining.is_empty() {
            let new = ids.enumerate().filter(|(_, id)| remaining.contains_key(id));
            self.0.splice(0..0, new.clone().map(|(_, id)| id));
            indices.splice(0..0, new.map(|(index, _)| index));
        }
        indices
    }

    fn move_to(&mut self, source: u64, target: u64, after: bool) {
        if source == target {
            return;
        }
        let (Some(from), Some(to)) = (
            self.0.iter().position(|&id| id == source),
            self.0.iter().position(|&id| id == target),
        ) else {
            return;
        };
        let target = to - usize::from(from < to);
        let source = self.0.remove(from);
        self.0.insert(target + usize::from(after), source);
    }
}

#[derive(Clone, Copy)]
pub(super) struct DraggedPin {
    pub(super) id: u64,
    /// Pointer offset from the row origin, in UI points.
    grab_offset: egui::Vec2,
}

fn handle_id(id: u64) -> egui::Id {
    egui::Id::unique(("pin-list-drag", id))
}

pub(super) fn active(ui: &egui::Ui) -> Option<Arc<DraggedPin>> {
    let ctx = ui.ctx();
    let drag = egui::DragAndDrop::payload::<DraggedPin>(ctx)?;
    if !ui.is_enabled() || ctx.input(interrupted) {
        cancel_drag(ctx, drag.id);
        None
    } else {
        Some(drag)
    }
}

pub fn cancel_pin_list_drag(ctx: &egui::Context) {
    if let Some(drag) = egui::DragAndDrop::payload::<DraggedPin>(ctx) {
        cancel_drag(ctx, drag.id);
    }
}

fn cancel_drag(ctx: &egui::Context, id: u64) {
    egui::DragAndDrop::clear_payload(ctx);
    if ctx.is_being_dragged(handle_id(id)) {
        ctx.stop_dragging();
    }
    ctx.request_repaint_of(egui::ViewportId::ROOT);
}

/// The lifted card stays in the drag layer even if its list slot is offscreen.
pub(super) fn lifted_row(
    ui: &mut egui::Ui,
    height: f32,
    drag: DraggedPin,
    paint: impl FnOnce(&mut egui::Ui),
) {
    let handle = handle_id(drag.id);
    if !ui.input(|input| input.pointer.primary_down()) || !ui.ctx().is_being_dragged(handle) {
        return;
    }
    let size = egui::vec2(ui.available_width(), height);
    let bounds = Rect::from_min_size(ui.max_rect().min, size);
    // A separate child keeps the floating card out of the list layout.
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
    child.dnd_drag_source(handle, drag, |ui| {
        ui.set_clip_rect(Rect::EVERYTHING);
        // egui centers its drag source. Preserve the original grab point instead.
        ui.with_visual_transform(
            egui::emath::TSTransform::from_translation(size * 0.5 - drag.grab_offset),
            paint,
        );
    });
}

fn state_id() -> egui::Id {
    egui::Id::unique("launcher-pin-list-order")
}

pub(super) fn indices(ui: &egui::Ui, pins: &[PinEntry<'_>]) -> Vec<usize> {
    ui.ctx().data_mut(|data| {
        data.get_temp_mut_or_default::<Order>(state_id())
            .indices(pins.iter().map(|pin| pin.id))
    })
}

fn interrupted(input: &egui::InputState) -> bool {
    !input.focused || drag_cancelled(input)
}

pub(super) fn handle(ui: &mut egui::Ui, row: Rect, id: u64, locale: Locale) -> Rect {
    let content = row.shrink2(egui::Vec2::from(LAUNCHER.pin_row_padding));
    let rect = Rect::from_center_size(
        egui::pos2((row.left() + content.left()) / 2.0, row.center().y),
        egui::vec2(LAUNCHER.pin_row_padding[0], row.height()),
    );
    let response = ui
        .interact(rect, handle_id(id), egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab)
        .hint(locale.text(Text::DragToReorder));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled(),
            locale.text(Text::DragToReorder),
        )
    });
    if response.drag_started_by(egui::PointerButton::Primary) && !ui.input(interrupted) {
        let grab = ui
            .input(|input| input.pointer.press_origin())
            .unwrap_or(row.min)
            - row.min;
        egui::DragAndDrop::set_payload(
            ui.ctx(),
            DraggedPin {
                id,
                grab_offset: grab,
            },
        );
        if ui.ctx().current_pass_index() == 0 {
            ui.ctx()
                .request_discard("paint the lifted list row on the drag-start frame");
        }
    }
    let color = if response.hovered() || response.dragged() {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let spacing = rect.width() / 3.0;
    for x in [-0.5, 0.5] {
        for y in [-1.0, 0.0, 1.0] {
            ui.painter().circle_filled(
                rect.center() + egui::vec2(x, y) * spacing,
                spacing / 4.0,
                color,
            );
        }
    }
    rect
}

pub(super) fn drop_target(ui: &egui::Ui, response: &egui::Response, id: u64) {
    if !ui.is_enabled() {
        return;
    }
    let Some(source) = response
        .dnd_hover_payload::<DraggedPin>()
        .filter(|source| source.id != id)
    else {
        return;
    };
    let Some(pointer) = ui.ctx().pointer_interact_pos() else {
        return;
    };
    let after = pointer.y > response.rect.center().y;
    let y = if after {
        response.rect.bottom()
    } else {
        response.rect.top()
    };
    ui.painter().line_segment(
        [
            Pos2::new(response.rect.left(), y),
            Pos2::new(response.rect.right(), y),
        ],
        egui::Stroke::new(
            ui.ctx().pixels_per_point().recip(),
            ui.visuals().selection.stroke.color,
        ),
    );
    if ui.input(|input| input.pointer.primary_released())
        && response.dnd_release_payload::<DraggedPin>().is_some()
    {
        ui.ctx().data_mut(|data| {
            data.get_temp_mut_or_default::<Order>(state_id())
                .move_to(source.id, id, after)
        });
        ui.ctx().request_repaint();
    }
}

pub(super) fn scroll(ui: &egui::Ui, row_height: f32) {
    if ui.is_enabled()
        && egui::DragAndDrop::has_payload_of_type::<DraggedPin>(ui.ctx())
        && let Some(pointer) = ui
            .ctx()
            .pointer_interact_pos()
            .filter(|point| ui.clip_rect().contains(*point))
    {
        // Let ScrollArea reveal the destination when the drag reaches an edge.
        ui.scroll_to_rect(
            Rect::from_center_size(pointer, egui::Vec2::splat(row_height)),
            None,
        );
    }
}

pub(super) fn forget(ctx: &egui::Context, id: u64) {
    ctx.data_mut(|data| {
        let Some(mut order) = data.remove_temp::<Order>(state_id()) else {
            return;
        };
        order.0.retain(|&existing| existing != id);
        if !order.0.is_empty() {
            data.insert_temp(state_id(), order);
        }
    });
    if egui::DragAndDrop::payload::<DraggedPin>(ctx).is_some_and(|source| source.id == id) {
        cancel_drag(ctx, id);
    }
}

#[cfg(test)]
mod tests;
