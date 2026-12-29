use super::*;
use crate::{
    editor::{Handle, Mark, Selection, TextDraft, View},
    ui::pointer::{PointerFrame, drag_cancelled, point_in_layer},
};
use egui::{Color32, Pos2, Stroke, StrokeKind, Vec2};

const HANDLE_HIT_RADIUS: f32 = 6.0;
const SHAPE_HIT_RADIUS: f32 = 5.0;

fn handles(session: &Session, ctx: &egui::Context, view: View) -> Vec<(Handle, Pos2)> {
    if session.text_edit.is_some() {
        return vec![];
    }
    let inset = Vec2::splat(HANDLE_SIZE / 2.0).min(view.image.size() / 2.0);
    let position = |point: Pos2| {
        view.point(point)
            .clamp(view.image.min + inset, view.image.max - inset)
    };
    let Some(target) = session.selected else {
        return vec![];
    };
    if let Selection::Mark(index) = target {
        let Some(mark) = session.revision().marks.get(index) else {
            return vec![];
        };
        if mark.tool == Tool::Arrow {
            return mark
                .points
                .iter()
                .take(2)
                .enumerate()
                .map(|(index, point)| {
                    (
                        Handle::Endpoint(index),
                        position(mark.transform.point(*point)),
                    )
                })
                .collect();
        }
        if !matches!(mark.tool, Tool::Rectangle | Tool::Text) {
            return vec![];
        }
    }
    let Some(rect) = session.selection_bounds(ctx) else {
        return vec![];
    };
    RESIZE_AXES
        .into_iter()
        .map(|axes| (Handle::Resize(axes), position(resize_anchor(rect, axes))))
        .collect()
}
fn cursor(handle: Handle, view: View) -> egui::CursorIcon {
    match handle {
        Handle::Move => egui::CursorIcon::Move,
        Handle::Endpoint(_) => egui::CursorIcon::Crosshair,
        Handle::Resize([x, y]) => {
            let x = if view.orientation.horizontal { -x } else { x };
            let y = if view.orientation.vertical { -y } else { y };
            resize_cursor([x, y])
        }
    }
}
fn segment_distance(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let vector = b - a;
    if vector.length_sq() == 0.0 {
        return point.distance(a);
    }
    point.distance(a + vector * ((point - a).dot(vector) / vector.length_sq()).clamp(0.0, 1.0))
}
fn hit_segment(point: Pos2, a: Pos2, b: Pos2, scale: Vec2, width: f32) -> bool {
    let normal = (b - a).normalized().rot90();
    let half_stroke = width * (normal * scale).length() / 2.0;
    segment_distance(point, a, b) <= SHAPE_HIT_RADIUS + half_stroke
}
fn hit_dot(point: Pos2, center: Pos2, radii: Vec2) -> bool {
    ((point - center) / (radii + Vec2::splat(SHAPE_HIT_RADIUS))).length_sq() <= 1.0
}
fn hit_arrow_head(mark: &Mark, view: View, point: Pos2, scale: Vec2) -> bool {
    let project = |p| view.mark_point(mark, p);
    mark.arrow_heads()
        .into_iter()
        .flatten()
        .any(|head| match head {
            egui::Shape::Circle(circle) => {
                hit_dot(point, project(circle.center), circle.radius * scale)
            }
            egui::Shape::Path(path) => {
                let points = path.points.iter().copied().map(project);
                let edges = points
                    .clone()
                    .zip(points.cycle().skip(1))
                    .take(path.points.len() - usize::from(!path.closed));
                if edges
                    .clone()
                    .any(|(a, b)| hit_segment(point, a, b, scale, path.stroke.width))
                {
                    return true;
                }
                // Filled heads are convex. Accept either winding after a flip.
                if path.closed && path.fill != Color32::TRANSPARENT {
                    let mut sides = edges.map(|(a, b)| (b - a).rot90().dot(point - a));
                    return sides.clone().all(|side| side >= 0.0) || sides.all(|side| side <= 0.0);
                }
                false
            }
            _ => false,
        })
}
fn hit(mark: &Mark, ctx: &egui::Context, view: View, point: Pos2) -> bool {
    if matches!(mark.tool, Tool::Arrow | Tool::Pen) {
        let scale = view.mark_scale(mark);
        return mark.points.windows(2).any(|pair| {
            hit_segment(
                point,
                view.mark_point(mark, pair[0]),
                view.mark_point(mark, pair[1]),
                scale,
                mark.style.line_width,
            )
        }) || (mark.tool == Tool::Arrow && hit_arrow_head(mark, view, point, scale))
            || (mark.tool == Tool::Pen
                && mark.points.len() == 1
                && hit_dot(
                    point,
                    view.mark_point(mark, mark.points[0]),
                    scale * mark.style.line_width / 2.0,
                ));
    }
    view.rect(mark.bounds(ctx))
        .expand(SHAPE_HIT_RADIUS)
        .contains(point)
}
fn hit_outline(mark: &Mark, view: View, point: Pos2) -> bool {
    let path = mark.outline_path();
    if path.is_empty() {
        // When the stroke consumes the entire shape, the renderer fills it.
        return true;
    }
    let scale = view.mark_scale(mark);
    let path = path.into_iter().map(|point| view.mark_point(mark, point));
    path.clone()
        .zip(path.cycle().skip(1))
        .any(|(a, b)| hit_segment(point, a, b, scale, mark.style.line_width))
}
fn pick_mark(
    session: &Session,
    ctx: &egui::Context,
    view: View,
    point: Option<Pos2>,
) -> Option<usize> {
    let point = point?;
    let mut interior = None;
    for (index, mark) in session.revision().marks.iter().enumerate().rev() {
        if !hit(mark, ctx, view, point) {
            continue;
        }
        if mark.tool != Tool::Rectangle || hit_outline(mark, view, point) {
            return Some(index);
        }
        // The empty interior is still a convenient grab area when nothing
        // visible is hit. It must leave other marks inside the outline editable.
        interior.get_or_insert(index);
    }
    interior
}

fn text_exit_keys(ui: &egui::Ui, id: u64, draft: &mut TextDraft, first: bool) -> (bool, bool) {
    if !first {
        return (false, false);
    }
    let focused = draft.focus || text_focused(ui.ctx(), id);
    ui.input_mut(|input| {
        if !focused {
            return (input.consume_key(egui::Modifiers::NONE, Key::Escape), false);
        }
        // The backend can deliver the key before or in the same frame as the
        // candidate result. TextEdit still receives all of the IME events.
        let mut ime_frame = draft.composing;
        for event in &input.events {
            match event {
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. })
                    if !matches!(text.as_str(), "\r" | "\n") =>
                {
                    draft.composing = !text.is_empty();
                    ime_frame |= draft.composing;
                }
                egui::Event::Ime(egui::ImeEvent::Commit(text))
                    if !matches!(text.as_str(), "\r" | "\n") =>
                {
                    draft.composing = false;
                    ime_frame |= !text.is_empty();
                }
                _ => {}
            }
        }
        if ime_frame {
            input.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Key {
                        key: Key::Enter | Key::Escape,
                        pressed: true,
                        ..
                    }
                )
            });
            return (false, false);
        }
        let escape = input.consume_key(egui::Modifiers::NONE, Key::Escape);
        let mut enter = false;
        input.events.retain(|event| {
            let plain_enter = matches!(
                event,
                egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                    if *modifiers == egui::Modifiers::NONE
            );
            enter |= plain_enter;
            !plain_enter
        });
        (escape, enter)
    })
}

pub(crate) fn paint(
    ui: &mut egui::Ui,
    id: u64,
    shared: &Mutex<Session>,
    focused: bool,
    enabled: bool,
    events: &dyn Fn(PinAction),
) -> bool {
    let Ok(mut session) = shared.lock() else {
        return false;
    };
    if !session.is_active() {
        return false;
    }
    let bounds = ui.input(egui::InputState::content_rect);
    let first = ui.ctx().current_pass_index() == 0;
    let interrupted = !enabled
        || !ui.is_enabled()
        || MenuInput::blocks_input(ui.ctx())
        || egui::Popup::is_any_open(ui.ctx())
        || ui.input(|input| input.pointer.secondary_pressed() || drag_cancelled(input));
    if first && interrupted && session.canvas_dragging() {
        session.finish_drag(false);
    }
    if first && focused && !interrupted {
        shortcuts(ui, id, &mut session, events);
    }
    let view = View {
        image: bounds,
        pixels: session.view,
        orientation: session.orientation,
    };
    let response = ui.interact(bounds, canvas_id(id), egui::Sense::click_and_drag());
    let pointer = ui.input(|input| input.pointer.interact_pos());
    let over_canvas = |&point: &Pos2| point_in_layer(ui, bounds, point);
    let over = pointer.filter(over_canvas);
    let (frame, down, shift, samples) = ui.input(|input| {
        let frame = if first {
            PointerFrame::read(&input.events, bounds, None)
        } else {
            PointerFrame::default()
        };
        let samples = if first
            && !interrupted
            && session.tool == Tool::Pen
            && (frame.press.is_some() || session.canvas_dragging())
        {
            frame
                .positions(&input.events)
                .map(|point| view.pixel(point))
                .collect()
        } else {
            Vec::new()
        };
        (
            frame,
            input.pointer.primary_down(),
            input.modifiers.shift,
            samples,
        )
    });
    let press_over = frame.press.filter(over_canvas);
    if press_over.is_some() && session.style_open {
        close_style(ui.ctx(), id, &mut session);
        emit(id, &session, Command::Changed, events);
    }
    let text_rect = session.text_edit.as_ref().map(|draft| {
        view.rect(draft.mark.bounds(ui.ctx()))
            .expand(HANDLE_HIT_RADIUS)
    });
    let in_text = |point| text_rect.is_some_and(|rect| rect.contains(point));
    let canvas_press = press_over.filter(|&point| !interrupted && !in_text(point));
    if canvas_press.is_some() {
        ui.memory_mut(|memory| memory.stop_text_input());
        if session.text_edit.is_some() {
            // Committing an empty text box can remove a mark and shift indices.
            session.commit_text(true);
            clear_text(ui.ctx(), id);
            emit(id, &session, Command::Changed, events);
        }
    }
    let handle = canvas_press.or(over).and_then(|point| {
        handles(&session, ui.ctx(), view)
            .into_iter()
            .min_by(|(_, a), (_, b)| a.distance_sq(point).total_cmp(&b.distance_sq(point)))
            .filter(|(_, position)| position.distance(point) <= HANDLE_HIT_RADIUS)
            .map(|(handle, _)| handle)
    });
    if first && !interrupted {
        if let Some(point) = canvas_press {
            let pixel = view.pixel(point);
            if let Some(handle) = handle
                && let Some(selected) = session.selected
            {
                session.transform(ui.ctx(), selected, handle, pixel);
            } else if session.tool == Tool::Crop
                && session.revision().crop != session.view
                && view.rect(session.revision().crop).contains(point)
            {
                session.transform(ui.ctx(), Selection::Crop, Handle::Move, pixel);
            } else if let Some(index) =
                pick_mark(&session, ui.ctx(), view, Some(point)).filter(|index| {
                    session.tool == Tool::Select
                        || session.selected == Some(Selection::Mark(*index))
                })
            {
                session.transform(ui.ctx(), Selection::Mark(index), Handle::Move, pixel);
            } else if session.tool == Tool::Text {
                // Open on the framework's completed click. Focusing a text
                // editor on press lets the canvas steal focus on release.
            } else if session.tool == Tool::Select {
                session.selected = None;
            } else {
                session.draw(pixel, view.local_to_source());
            }
        }
        if session.canvas_dragging() {
            let end = frame
                .release
                .map(|(point, modifiers)| (point, modifiers.shift))
                .or_else(|| pointer.filter(|_| down).map(|point| (point, shift)));
            if let Some((point, shift)) = end {
                session.drag_canvas(ui.ctx(), view.pixel(point), shift, samples.into_iter());
            }
            if frame.release.is_some() && session.finish_drag(true) {
                emit(id, &session, Command::Changed, events);
            }
            if !down {
                session.finish_drag(false);
            }
        }
        // Finishing or rejecting a drag replaces the preview revision. Hit-test
        // that revision again before interpreting a completed click.
        let hit_mark = pick_mark(&session, ui.ctx(), view, over);
        if response.clicked()
            && let Some(point) = over.filter(|&point| !in_text(point))
        {
            let text = hit_mark.filter(|index| session.revision().marks[*index].tool == Tool::Text);
            // egui can count a recent toolbar click toward the next double click.
            if session.tool == Tool::Text
                || (text.is_some() && (response.double_clicked() || response.triple_clicked()))
            {
                session.begin_text(ui.ctx(), view.pixel(point), text, view.local_to_source());
            }
        }
        if over.is_some_and(|point| !in_text(point)) {
            let icon = if let Some(handle) = handle {
                cursor(handle, view)
            } else if hit_mark.is_some_and(|index| {
                session.tool == Tool::Select || session.selected == Some(Selection::Mark(index))
            }) {
                egui::CursorIcon::Move
            } else if session.tool == Tool::Text {
                egui::CursorIcon::Text
            } else if session.tool == Tool::Select {
                egui::CursorIcon::Default
            } else if session.tool == Tool::Crop
                && session.revision().crop != session.view
                && over.is_some_and(|point| view.rect(session.revision().crop).contains(point))
            {
                egui::CursorIcon::Move
            } else {
                egui::CursorIcon::Crosshair
            };
            ui.ctx().set_cursor_icon(icon);
        }
    }
    let painter = ui
        .painter()
        .with_clip_rect(bounds.intersect(ui.clip_rect()));
    if let Some(texture) = &session.texture {
        painter.image(texture.id(), bounds, session.uv(), Color32::WHITE);
    }
    let editing = session.text_edit.as_ref().and_then(|draft| draft.index);
    let marks = session
        .revision()
        .marks
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != editing)
        .map(|(_, mark)| mark.clone())
        .collect();
    painting::annotations(&painter, view, marks);
    let crop = view.rect(session.revision().crop).intersect(bounds);
    if crop != bounds {
        for rect in [
            Rect::from_min_max(bounds.min, egui::pos2(bounds.max.x, crop.min.y)),
            Rect::from_min_max(egui::pos2(bounds.min.x, crop.max.y), bounds.max),
            Rect::from_min_max(
                egui::pos2(bounds.min.x, crop.min.y),
                egui::pos2(crop.min.x, crop.max.y),
            ),
            Rect::from_min_max(
                egui::pos2(crop.max.x, crop.min.y),
                egui::pos2(bounds.max.x, crop.max.y),
            ),
        ] {
            if rect.is_positive() {
                painter.rect_filled(rect, 0, Color32::from_black_alpha(85));
            }
        }
    }
    if let Some(rect) = session
        .selection_bounds(ui.ctx())
        .filter(|_| session.text_edit.is_none())
    {
        let arrow = match session.selected {
            Some(Selection::Mark(index)) => session
                .revision()
                .marks
                .get(index)
                .is_some_and(|mark| mark.tool == Tool::Arrow),
            _ => false,
        };
        if !arrow {
            painter.rect_stroke(
                view.rect(rect),
                0,
                Stroke::new(
                    ui.ctx().pixels_per_point().recip(),
                    ui.visuals().selection.stroke.color,
                ),
                StrokeKind::Inside,
            );
        }
        for (_, point) in handles(&session, ui.ctx(), view) {
            painter.rect(
                Rect::from_center_size(point, Vec2::splat(HANDLE_SIZE)),
                0,
                ui.visuals().panel_fill,
                ui.visuals().selection.stroke,
                StrokeKind::Inside,
            );
        }
    }
    if let Some(draft) = session.text_edit.as_mut() {
        if draft.focus {
            clear_text(ui.ctx(), id);
        }
        let rect = view.rect(draft.mark.bounds(ui.ctx()));
        let layout = draft.mark.text_layout();
        let scale = view.mark_scale(&draft.mark);
        let padding = crate::editor::TEXT_PADDING * scale;
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _width: f32| {
            layout.editing_galley(ui.ctx(), text.as_str(), scale)
        };
        let text_id = text_input_id(id);
        let (escape, enter) = text_exit_keys(ui, id, draft, first);
        let output = ui
            .scope_builder(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_clip_rect(ui.clip_rect().intersect(bounds));
                    ui.spacing_mut().interact_size.y = 0.0;
                    if draft.mark.text.is_empty() {
                        let color = ui.visuals().weak_text_color();
                        let galley =
                            crate::editor::placeholder_galley(ui.ctx(), draft.mark.style.font_size);
                        ui.painter()
                            .with_clip_rect(ui.clip_rect().intersect(rect.shrink2(padding)))
                            .galley(
                                rect.min + padding,
                                crate::editor::scale_text_galley(galley, scale),
                                color,
                            );
                    }
                    let editing = draft.drag.is_none();
                    let edit = egui::TextEdit::multiline(&mut draft.mark.text)
                        .id(text_id)
                        .margin(egui::Margin::ZERO)
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(
                            padding.x.round() as i8,
                            padding.y.round() as i8,
                        )))
                        .font(egui::FontId::proportional(
                            draft.mark.style.font_size * scale.y,
                        ))
                        .text_color(draft.mark.style.color)
                        .layouter(&mut layouter)
                        .desired_rows(1)
                        .desired_width(rect.width())
                        .min_size(rect.size())
                        .return_key(egui::KeyboardShortcut::new(
                            egui::Modifiers::SHIFT,
                            Key::Enter,
                        ));
                    let filter = egui::EventFilter {
                        // Keep egui from surrendering focus before the editor
                        // can tell a candidate's Escape from a cancel command.
                        escape: true,
                        ..edit.get_event_filter()
                    };
                    ui.add_enabled(editing, edit.event_filter(filter))
                },
            )
            .inner;
        painter.rect_stroke(
            output.rect,
            0,
            Stroke::new(
                ui.ctx().pixels_per_point().recip(),
                ui.visuals().selection.stroke.color,
            ),
            StrokeKind::Inside,
        );
        let frame = super::text_frame::interact(
            ui,
            id,
            draft,
            view,
            output.rect,
            interrupted || escape,
            frame.release.map(|(point, _)| point),
        );
        if draft.focus {
            output.request_focus();
            draft.focus = false;
        }
        let dragging = draft.drag.is_some();
        if let Some(before) = frame.before {
            session.checkpoint_text_drag(before);
        }
        match frame.release {
            Some(super::text_frame::Release::Unchanged) => output.request_focus(),
            Some(super::text_frame::Release::Changed) => {
                if session.finish_text_drag() {
                    emit(id, &session, Command::Changed, events);
                }
            }
            None if escape || enter || (output.lost_focus() && !dragging) => {
                session.commit_text(!escape);
                clear_text(ui.ctx(), id);
                emit(id, &session, Command::Changed, events);
            }
            None if output.changed() || frame.changed => {
                ui.ctx().request_discard("annotation text extent changed");
                emit(id, &session, Command::Changed, events);
            }
            None => {}
        }
    } else {
        clear_text(ui.ctx(), id);
    }
    true
}
