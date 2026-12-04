//! Standard egui drag responses around TextEdit, leaving its interior for text input.
use super::*;
use crate::editor::{Handle, TextDraft, TextFrameDrag, View, transformed_rect};
use egui::{PointerButton, StrokeKind, Vec2};

pub(super) enum Release {
    Unchanged,
    Changed,
}

#[derive(Default)]
pub(super) struct Interaction {
    pub changed: bool,
    pub release: Option<Release>,
    pub before: Option<crate::editor::Mark>,
}

pub(super) fn interact(
    ui: &mut egui::Ui,
    id: u64,
    draft: &mut TextDraft,
    view: View,
    rect: Rect,
    interrupted: bool,
    release: Option<egui::Pos2>,
) -> Interaction {
    let mut result = Interaction::default();
    let first = ui.ctx().current_pass_index() == 0;
    let mut cancel = interrupted || !ui.input(|input| input.focused);
    let button = PointerButton::Primary;
    let half = HANDLE_SIZE / 2.0;
    let edges = [
        Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + half)),
        Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - half), rect.max),
        Rect::from_min_max(rect.min, egui::pos2(rect.left() + half, rect.bottom())),
        Rect::from_min_max(egui::pos2(rect.right() - half, rect.top()), rect.max),
    ]
    .map(|area| (None, area));
    let handles = RESIZE_AXES.map(|axes| {
        let handle = Rect::from_center_size(resize_anchor(rect, axes), Vec2::splat(HANDLE_SIZE));
        ui.painter().rect(
            handle,
            0,
            ui.visuals().panel_fill,
            ui.visuals().selection.stroke,
            StrokeKind::Inside,
        );
        (Some(axes), handle)
    });
    for (index, (resize_axes, area)) in edges.into_iter().chain(handles).enumerate() {
        let cursor = resize_axes.map_or(egui::CursorIcon::Move, resize_cursor);
        let response = ui
            .interact(
                area,
                egui::Id::unique(("annotation-text-frame", id, index)),
                egui::Sense::drag(),
            )
            .on_hover_cursor(cursor);
        if !first || cancel {
            continue;
        }
        if response.drag_started_by(button)
            && let Some(origin) = ui.input(|input| input.pointer.press_origin())
        {
            draft.drag = Some(TextFrameDrag {
                before: draft.mark.clone(),
                rect,
                origin,
                resize_axes,
            });
        }
        let release = release.filter(|_| response.drag_stopped_by(button));
        if (response.dragged_by(button) || release.is_some())
            && let Some(drag) = &draft.drag
            && let Some(point) = release.or_else(|| ui.input(|input| input.pointer.interact_pos()))
        {
            let target = transformed_rect(
                drag.rect,
                drag.resize_axes.map_or(Handle::Move, Handle::Resize),
                point,
                drag.origin,
                view.image.union(drag.rect),
            );
            let mark = if target == drag.rect {
                drag.before.clone()
            } else if let Some(axes) = drag.resize_axes {
                drag.before.resized_text_input(ui.ctx(), view, target, axes)
            } else {
                drag.before
                    .translated(view.local_to_source().vector(target.min - drag.rect.min))
            };
            if mark != draft.mark {
                // Keep typed text as the undo baseline once the frame moves.
                if draft.mark == drag.before {
                    result.before = Some(drag.before.clone());
                }
                draft.mark = mark;
                result.changed = true;
            }
        }
        if response.drag_stopped() && draft.drag.is_some() {
            if release.is_some()
                && let Some(drag) = draft.drag.take()
            {
                result.release = Some(if draft.mark == drag.before {
                    Release::Unchanged
                } else {
                    Release::Changed
                });
            } else {
                cancel = true;
            }
        }
    }
    if first
        && cancel
        && let Some(drag) = draft.drag.take()
    {
        draft.mark = drag.before;
        result.changed = true;
        ui.ctx().stop_dragging();
    }
    result
}
