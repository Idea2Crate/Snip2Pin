//! Translate explicit user input into semantic adjustments, never geometry.
use eframe::egui::{self, Event, Modifiers, MouseWheelUnit};
use snip2pin::pin::{FAST_ZOOM_FACTOR, FINE_ZOOM_FACTOR, Zoom, ZoomAnchor};

use super::{
    Action, InputSpace,
    session::{Owner, Session, Target},
};
use crate::ui::pointer::point_in_layer;

pub(super) fn reserved(modifiers: Modifiers) -> bool {
    modifiers.ctrl || modifiers.command || modifiers.mac_cmd || modifiers.alt
}

struct GestureZoom {
    anchor: ZoomAnchor,
    ordinary: f32,
    fast: f32,
    pinch: f32,
}

#[derive(Default)]
struct ZoomBatch {
    gesture: Option<GestureZoom>,
    commands: Vec<Zoom>,
}

impl ZoomBatch {
    fn at(&mut self, anchor: ZoomAnchor) -> &mut GestureZoom {
        if self
            .gesture
            .as_ref()
            .is_some_and(|gesture| gesture.anchor != anchor)
        {
            self.flush();
        }
        self.gesture.get_or_insert(GestureZoom {
            anchor,
            ordinary: 0.0,
            fast: 0.0,
            pinch: 1.0,
        })
    }

    fn flush(&mut self) {
        if let Some(gesture) = self.gesture.take() {
            let factor = FINE_ZOOM_FACTOR.powf(gesture.ordinary)
                * FAST_ZOOM_FACTOR.powf(gesture.fast)
                * gesture.pinch;
            if factor.is_finite() && factor > 0.0 && factor != 1.0 {
                self.commands.push(Zoom::At {
                    factor,
                    anchor: gesture.anchor,
                });
            }
        }
    }
}

fn keyboard_zoom(key: egui::Key, shift: bool) -> Option<Zoom> {
    match key {
        egui::Key::Plus | egui::Key::Equals => Some(if shift {
            Zoom::Scale(FAST_ZOOM_FACTOR)
        } else {
            Zoom::In
        }),
        egui::Key::Minus => Some(if shift {
            Zoom::Scale(FAST_ZOOM_FACTOR.recip())
        } else {
            Zoom::Out
        }),
        egui::Key::Num0 => Some(Zoom::Original),
        _ => None,
    }
}

fn wheel_points(
    unit: MouseWheelUnit,
    delta: egui::Vec2,
    points_per_line: f32,
    page_size: egui::Vec2,
    zoom: f32,
) -> egui::Vec2 {
    match unit {
        MouseWheelUnit::Line => delta * points_per_line,
        MouseWheelUnit::Point => delta * zoom,
        MouseWheelUnit::Page => delta * page_size * zoom,
    }
}

fn wheel_steps(
    unit: MouseWheelUnit,
    delta_y: f32,
    points_per_line: f32,
    page_height: f32,
    zoom: f32,
) -> f32 {
    match unit {
        MouseWheelUnit::Line => delta_y,
        MouseWheelUnit::Page if points_per_line.is_finite() && points_per_line > 0.0 => {
            delta_y * page_height * zoom / points_per_line
        }
        _ => 0.0,
    }
}

pub(super) fn adjust(
    ui: &egui::Ui,
    id: u64,
    focused: bool,
    space: InputSpace,
    continuation: bool,
    emit: &dyn Fn(Action),
) {
    let bounds = ui.input(egui::InputState::content_rect);
    let owner = ui
        .ctx()
        .data(|data| data.get_temp::<Owner>(super::session::owner_key()));
    let page_size = if continuation {
        ui.input(|input| {
            input
                .raw
                .viewports
                .get(&owner?.viewport)?
                .inner_rect
                .map(|rect| rect.size())
        })
        .unwrap_or(egui::Vec2::ZERO)
    } else {
        bounds.size()
    };
    let stamp = (ui.ctx().viewport_id(), ui.input(|input| input.time));
    let gesture_enabled = owner.is_none_or(|owner| owner.pin == id && owner.handled != stamp);
    let pointer_down = ui.input(|input| input.pointer.any_down());
    let can_zoom = gesture_enabled && !pointer_down;
    let hovered = if continuation {
        None
    } else {
        ui.input(|input| input.pointer.hover_pos())
            .filter(|&point| point_in_layer(ui, bounds, point))
    };
    let mut session = ui
        .ctx()
        .data(|data| data.get_temp::<Session>(super::session::key(id)));
    if pointer_down {
        session = None;
    }
    let points_per_line = ui
        .ctx()
        .options(|options| options.input_options.line_scroll_speed);
    let zoom = ui.ctx().zoom_factor();
    let target = Target {
        hovered,
        bounds,
        space,
    };
    let scroll_zoom_speed = ui
        .ctx()
        .options(|options| options.input_options.scroll_zoom_speed);
    let zooms = ui.input(|input| {
        let mut batch = ZoomBatch::default();
        let explicit_zoom = input
            .events
            .iter()
            .any(|event| matches!(event, Event::Zoom(_)));
        for event in &input.events {
            if gesture_enabled
                && matches!(
                    event,
                    Event::MouseWheel {
                        phase: egui::TouchPhase::End | egui::TouchPhase::Cancel,
                        ..
                    }
                )
            {
                session = None;
                continue;
            }
            match event {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if focused && !reserved(*modifiers) => {
                    if let Some(command) = keyboard_zoom(*key, modifiers.shift) {
                        batch.flush();
                        batch.commands.push(command);
                    }
                }
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    phase,
                    ..
                } if can_zoom
                    && (!reserved(*modifiers)
                        || (modifiers.ctrl && !modifiers.alt && !modifiers.mac_cmd)) =>
                {
                    // Plain precision scrolling does not manipulate windows.
                    // Ctrl+wheel remains a pinch fallback; native Zoom wins.
                    if (modifiers.ctrl && explicit_zoom)
                        || (!modifiers.ctrl && *unit == MouseWheelUnit::Point)
                    {
                        continue;
                    }
                    let Some(anchor) = Session::anchor(
                        &mut session,
                        *phase == egui::TouchPhase::Start,
                        input.time,
                        target,
                    ) else {
                        continue;
                    };
                    let gesture = batch.at(anchor);
                    if modifiers.ctrl {
                        let points = wheel_points(*unit, *delta, points_per_line, page_size, zoom);
                        let factor = ((points.x + points.y) * scroll_zoom_speed).exp();
                        if factor.is_finite() && factor > 0.0 {
                            gesture.pinch *= factor;
                        }
                        continue;
                    }
                    let steps = wheel_steps(*unit, delta.y, points_per_line, page_size.y, zoom);
                    if steps.is_finite() {
                        if modifiers.shift {
                            gesture.fast += steps;
                        } else {
                            gesture.ordinary += steps;
                        }
                    }
                }
                Event::Zoom(factor)
                    if can_zoom
                        && !input.modifiers.alt
                        && !input.modifiers.mac_cmd
                        && (!input.modifiers.command || input.modifiers.ctrl)
                        && factor.is_finite()
                        && *factor > 0.0 =>
                {
                    if let Some(anchor) = Session::anchor(&mut session, false, input.time, target) {
                        batch.at(anchor).pinch *= factor;
                    }
                }
                _ => {}
            }
        }
        batch.flush();
        batch.commands
    });
    if gesture_enabled {
        ui.ctx().data_mut(|data| match session {
            Some(session) => {
                data.insert_temp(super::session::key(id), session);
                if session.owns_target() {
                    data.insert_temp(
                        super::session::owner_key(),
                        Owner {
                            pin: id,
                            viewport: owner.map_or(stamp.0, |owner| owner.viewport),
                            handled: stamp,
                        },
                    );
                } else if owner.is_some_and(|owner| owner.pin == id) {
                    data.remove::<Owner>(super::session::owner_key());
                }
            }
            None => {
                data.remove_by_type::<Session>();
                data.remove::<Owner>(super::session::owner_key());
            }
        });
    }
    if !zooms.is_empty() {
        emit(Action::Zoom(id, zooms));
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
    }
    if !continuation {
        super::keyboard::adjust(ui, id, focused, emit);
    }
}
