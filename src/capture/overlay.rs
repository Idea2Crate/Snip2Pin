use eframe::egui::{
    self, Color32, ColorImage, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle,
    emath::GuiRounding,
};
use snip2pin::{
    capture::{CaptureSurface, WindowBounds},
    geometry::{self, PixelRect},
    pin::{CaptureCrop, PinBitmap},
};
use std::sync::Arc;

use super::{pointer::PointerFrame, style::OVERLAY};

pub struct Selection {
    source: Arc<ColorImage>,
    texture: TextureHandle,
    surface: CaptureSurface,
    /// Front-to-back window regions in this frozen display's source pixels.
    windows: Vec<PixelRect>,
    gesture: Option<Gesture>,
    focus_requested: bool,
}

struct Gesture {
    origin: Pos2,
    dragging: bool,
}

pub enum Action {
    Activate,
    Cancel,
    Select(PixelRect),
}

fn image_rect(bounds: Rect, pixels: [u32; 2], rect: PixelRect) -> Rect {
    let placement = geometry::pin_placement(rect, pixels, bounds.min.into(), bounds.size().into());
    Rect::from_min_size(placement.position.into(), placement.size.into())
}

fn contains_image_point(bounds: Rect, point: Pos2) -> bool {
    point.x >= bounds.min.x
        && point.x < bounds.max.x
        && point.y >= bounds.min.y
        && point.y < bounds.max.y
}

impl Selection {
    pub fn new(
        ctx: &egui::Context,
        source: Arc<ColorImage>,
        surface: CaptureSurface,
        windows: impl IntoIterator<Item = WindowBounds>,
    ) -> Self {
        let windows = surface.window_regions(windows, source.resolution().map(|side| side as u32));
        let texture = ctx.load_texture("frozen-capture", source.clone(), PinBitmap::SAMPLING);
        Self {
            source,
            texture,
            surface,
            windows,
            gesture: None,
            focus_requested: false,
        }
    }

    pub fn set_active(&mut self, ctx: &egui::Context, active: bool) {
        if active && !self.focus_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        self.focus_requested = active;
    }

    pub fn crop(&self, rect: PixelRect) -> Option<CaptureCrop> {
        CaptureCrop::new(&self.source, rect, self.surface.placement(), &self.texture)
    }

    fn pixel_size(&self) -> [u32; 2] {
        self.source.resolution().map(|side| side as u32)
    }

    fn full_display(&self) -> PixelRect {
        let [width, height] = self.pixel_size();
        PixelRect {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    fn target_at(&self, bounds: Rect, point: Pos2) -> Option<PixelRect> {
        contains_image_point(bounds, point).then(|| {
            self.window_at(bounds, point)
                .unwrap_or_else(|| self.full_display())
        })
    }

    fn paint_target(&self, ui: &egui::Ui, bounds: Rect, pixels: PixelRect, color: Color32) {
        let target = image_rect(bounds, self.pixel_size(), pixels);
        // Clip the same frozen image instead of resampling the selected region.
        ui.painter().with_clip_rect(target).image(
            self.texture.id(),
            bounds,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        ui.painter().rect_stroke(
            target,
            0,
            Stroke::new(OVERLAY.stroke, color),
            StrokeKind::Inside,
        );
    }

    fn window_at(&self, bounds: Rect, point: Pos2) -> Option<PixelRect> {
        bounds.contains(point).then_some(())?;
        let pixels = self.pixel_size();
        self.windows
            .iter()
            .copied()
            .find(|window| contains_image_point(image_rect(bounds, pixels, *window), point))
    }
}

// egui rounds layout to 1/32 of a point. The frozen image and selection
// must share the actual pixel edges even at fractional display scales.
fn image_bounds(ui: &egui::Ui) -> Rect {
    ui.max_rect().round_to_pixels(ui.pixels_per_point())
}

/// Paint the complete first capture frame without consuming input or focus.
pub fn prepare(ui: &mut egui::Ui, selection: &Selection, active: bool) {
    let bounds = image_bounds(ui);
    paint_background(ui, selection, bounds);
    if active {
        super::screen_hint::show(
            ui,
            bounds,
            crate::i18n::locale(ui.ctx()).text(crate::i18n::Text::SelectionHelp),
        );
    }
}

fn paint_background(ui: &egui::Ui, selection: &Selection, bounds: Rect) {
    ui.painter().image(
        selection.texture.id(),
        bounds,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    ui.painter().rect_filled(bounds, 0, OVERLAY.unselected_fill);
}

pub fn show(ui: &mut egui::Ui, selection: &mut Selection, active: bool) -> Option<Action> {
    selection.set_active(ui.ctx(), active);
    show_selection(ui, selection, active, None)
}

pub fn cancel_requested(input: &egui::InputState) -> bool {
    input.key_pressed(egui::Key::Escape) || input.viewport().close_requested()
}

/// Present the selection in an existing viewport, with an accessible cancel button.
pub fn show_embedded(
    ctx: &egui::Context,
    bounds: Rect,
    selection: &mut Selection,
) -> Option<Action> {
    let id = egui::Id::unique("capture-overlay");
    let order = egui::Order::Foreground;
    ctx.move_to_top(egui::LayerId::new(order, id));
    egui::Area::new(id)
        .order(order)
        .fixed_pos(bounds.min)
        .constrain(false)
        .movable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            // Don't show a crosshair while egui still routes clicks to the layer below.
            if ui.is_sizing_pass() {
                ui.set_min_size(bounds.size());
                return ui.input(cancel_requested).then_some(Action::Cancel);
            }
            ui.set_max_size(bounds.size());
            ui.set_clip_rect(bounds);
            show_with_cancel(ui, selection)
        })
        .inner
}

fn show_with_cancel(ui: &mut egui::Ui, selection: &mut Selection) -> Option<Action> {
    let bounds = ui.max_rect();
    let label = crate::i18n::locale(ui.ctx()).text(crate::i18n::Text::CancelCapture);
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    let padding = egui::Vec2::from(OVERLAY.hint_padding);
    let size = (galley.size() + padding * 2.0)
        .max(egui::vec2(0.0, OVERLAY.hint_min_height))
        .min(bounds.size());
    let rect = Rect::from_center_size(
        Pos2::new(
            bounds.center().x,
            (bounds.bottom() - padding.y - size.y / 2.0).max(bounds.top() + size.y / 2.0),
        ),
        size,
    );
    let action = show_selection(ui, selection, true, Some(rect));
    if ui.put(rect, egui::Button::new(label)).clicked() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
        Some(Action::Cancel)
    } else {
        action
    }
}

fn show_selection(
    ui: &mut egui::Ui,
    selection: &mut Selection,
    active: bool,
    cancel: Option<Rect>,
) -> Option<Action> {
    let bounds = image_bounds(ui);
    let frame = ui.input(|input| {
        PointerFrame::read(
            &input.events,
            bounds,
            selection.gesture.as_ref().map(|gesture| gesture.origin),
        )
    });
    let activate = !active && frame.entered;
    paint_background(ui, selection, bounds);
    let response = ui.allocate_rect(bounds, Sense::click_and_drag());
    let over_cancel = ui
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|point| cancel.is_some_and(|rect| rect.contains(point)));
    ui.ctx().set_cursor_icon(if over_cancel {
        egui::CursorIcon::Default
    } else {
        egui::CursorIcon::Crosshair
    });
    if ui.input(cancel_requested) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
        return Some(Action::Cancel);
    }
    if frame.touch_cancelled {
        selection.gesture = None;
        ui.ctx().stop_dragging();
        return activate.then_some(Action::Activate);
    }
    if (active || activate)
        && let Some(point) = frame.press
    {
        selection.gesture = (bounds.contains(point)
            && !cancel.is_some_and(|rect| rect.contains(point)))
        .then_some(Gesture {
            origin: point,
            dragging: false,
        });
    }
    // A complete fast gesture may arrive before the next frame, leaving no
    // in-progress drag response. Use egui's own click classification, retaining
    // the original press instead of guessing a new threshold or anchor.
    let blank_drag = frame.moved
        && selection
            .gesture
            .as_ref()
            .is_some_and(|gesture| selection.window_at(bounds, gesture.origin).is_none());
    let released = frame.release.is_some();
    let (current, clicked, down) = ui.input(|input| {
        (
            frame
                .release
                .map(|(point, _)| point)
                .or_else(|| input.pointer.interact_pos()),
            released && input.pointer.primary_clicked(),
            input.pointer.primary_down(),
        )
    });
    let released_drag = released
        && selection
            .gesture
            .as_ref()
            .is_some_and(|gesture| !clicked || blank_drag || gesture.dragging);
    // The backend may still report a held pointer after a touch cancellation.
    // Anchor only to a received press, even while display activation is pending.
    if let Some(gesture) = &mut selection.gesture {
        gesture.dragging |= response.drag_started_by(egui::PointerButton::Primary)
            || released_drag
            || (blank_drag && down);
    }
    let drag = selection
        .gesture
        .as_ref()
        .filter(|gesture| gesture.dragging);
    if let (Some(gesture), Some(current)) = (drag, current) {
        let selected =
            selection
                .surface
                .drag_region(bounds, gesture.origin, current, selection.pixel_size());
        if let Some(pixels) = selected {
            selection.paint_target(ui, bounds, pixels, Color32::WHITE);
        }
        if released && (response.drag_stopped_by(egui::PointerButton::Primary) || released_drag) {
            if selected.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
            }
            selection.gesture = None;
            return selected.map(Action::Select);
        }
    }
    let hovered = (active || activate)
        .then(|| {
            current.map_or(Some(selection.full_display()), |point| {
                selection.target_at(bounds, point)
            })
        })
        .flatten();
    if drag.is_none()
        && let Some(rect) = hovered
    {
        selection.paint_target(ui, bounds, rect, OVERLAY.highlight);
        // The layer can receive a complete click on its very first frame,
        // before egui has a prior-frame widget hit map. The retained in-bounds
        // press binds this layer; egui still decides whether the gesture clicked.
        if clicked
            && selection
                .gesture
                .as_ref()
                .and_then(|gesture| selection.target_at(bounds, gesture.origin))
                == Some(rect)
        {
            selection.gesture = None;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
            return Some(Action::Select(rect));
        }
    }
    if active && drag.is_none() {
        super::screen_hint::show(
            ui,
            bounds,
            crate::i18n::locale(ui.ctx()).text(crate::i18n::Text::SelectionHelp),
        );
    }
    if released {
        selection.gesture = None;
    }
    activate.then_some(Action::Activate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generated_selection(
        ctx: &egui::Context,
        pixels: [u32; 2],
        step: [u32; 2],
        windows: Vec<PixelRect>,
    ) -> Selection {
        let image = ColorImage::filled(pixels.map(|side| side as usize), Color32::WHITE);
        Selection::new(
            ctx,
            Arc::new(image),
            CaptureSurface::native(
                WindowBounds {
                    origin: [0.0; 2],
                    size: pixels.map(f64::from),
                },
                1.0,
                step,
            ),
            windows.into_iter().map(|rect| WindowBounds {
                origin: [rect.x, rect.y].map(f64::from),
                size: [rect.width, rect.height].map(f64::from),
            }),
        )
    }

    fn primary_button(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn selection_frame(
        ctx: &egui::Context,
        selection: &mut Selection,
        bounds: Rect,
        events: Vec<egui::Event>,
    ) -> (Option<Action>, egui::FullOutput) {
        let mut action = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |ui| action = show(ui, selection, true),
        );
        output.textures_delta.clear();
        (action, output)
    }

    #[test]
    fn embedded_crosshair_only_appears_when_the_overlay_can_receive_clicks() {
        let ctx = egui::Context::default();
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0));
        let mut selection = generated_selection(&ctx, [640, 480], [1, 1], Vec::new());
        let input = egui::RawInput {
            screen_rect: Some(bounds),
            ..Default::default()
        };
        for _ in 0..2 {
            let mut output = ctx.run_ui(input.clone(), |ui| {
                show_embedded(ui.ctx(), bounds, &mut selection);
            });
            output.textures_delta.clear();
            if output.platform_output.cursor_icon == egui::CursorIcon::Crosshair {
                let layer = ctx.layer_id_at(bounds.center()).unwrap();
                assert_eq!(layer.order, egui::Order::Foreground);
                return;
            }
        }
        panic!("the capture overlay never became interactive");
    }

    #[test]
    fn preparing_capture_paints_image_and_help_without_consuming_input_or_focus() {
        let ctx = egui::Context::default();
        let selection = generated_selection(&ctx, [640, 480], [1, 1], Vec::new());
        let texture = selection.texture.id();
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0));
        let input = egui::RawInput {
            screen_rect: Some(bounds),
            events: vec![egui::Event::PointerButton {
                pos: egui::pos2(50.0, 50.0),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| prepare(ui, &selection, true));
        output.textures_delta.clear();
        assert!(output.shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == texture)
        ));
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape, egui::Shape::Text(_)))
        );
        assert!(
            output
                .viewport_output
                .values()
                .flat_map(|viewport| &viewport.commands)
                .all(|command| !matches!(command, egui::ViewportCommand::Focus))
        );
    }

    #[test]
    fn touchscreen_region_and_cancel_use_the_same_selection_path() {
        for cancel in [false, true] {
            let ctx = egui::Context::default();
            let mut selection = generated_selection(&ctx, [640, 480], [1, 1], Vec::new());
            let touch = |phase, pos| egui::Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase,
                pos,
                force: None,
            };
            let pointer = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let start = egui::pos2(40.0, 50.0);
            let end = egui::pos2(140.0, 130.0);
            let frames = [
                vec![
                    touch(egui::TouchPhase::Start, start),
                    egui::Event::PointerMoved(start),
                    pointer(start, true),
                ],
                vec![
                    touch(egui::TouchPhase::Move, end),
                    egui::Event::PointerMoved(end),
                ],
                if cancel {
                    vec![
                        touch(egui::TouchPhase::Cancel, end),
                        egui::Event::PointerGone,
                    ]
                } else {
                    vec![
                        touch(egui::TouchPhase::End, end),
                        pointer(end, false),
                        egui::Event::PointerGone,
                    ]
                },
            ];
            let selected = std::cell::RefCell::new(Vec::new());
            for (frame, events) in frames.into_iter().enumerate() {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(640.0, 480.0),
                        )),
                        events,
                        time: Some(frame as f64),
                        ..Default::default()
                    },
                    |ui| {
                        if let Some(Action::Select(rect)) = show(ui, &mut selection, true) {
                            selected.borrow_mut().push(rect);
                        }
                    },
                );
                output.textures_delta.clear();
            }
            assert_eq!(
                selected.into_inner(),
                if cancel {
                    Vec::new()
                } else {
                    vec![PixelRect {
                        x: 40,
                        y: 50,
                        width: 100,
                        height: 80,
                    }]
                }
            );
        }
    }

    #[test]
    fn batched_blank_gestures_distinguish_clicks_from_tiny_round_trip_drags() {
        for round_trip in [false, true] {
            let ctx = egui::Context::default();
            let mut selection = generated_selection(&ctx, [640, 480], [1, 1], Vec::new());
            let start = egui::pos2(600.0, 400.0);
            let button = |pressed| egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let mut events = vec![
                egui::Event::PointerMoved(egui::pos2(20.0, 20.0)),
                egui::Event::PointerMoved(start),
                button(true),
            ];
            if round_trip {
                events.extend([
                    egui::Event::PointerMoved(start + egui::Vec2::splat(2.0)),
                    egui::Event::PointerMoved(start),
                ]);
            }
            events.push(button(false));
            events.push(egui::Event::PointerMoved(egui::pos2(400.0, 300.0)));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let action = show(ui, &mut selection, true);
                    if round_trip {
                        assert!(
                            action.is_none(),
                            "an empty round-trip drag must not become a full-screen click"
                        );
                    } else {
                        assert!(
                            matches!(
                                action,
                                Some(Action::Select(PixelRect {
                                    x: 0,
                                    y: 0,
                                    width: 640,
                                    height: 480
                                }))
                            ),
                            "hover motion before a press must not turn a click into a drag"
                        );
                    }
                },
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn unrecognized_areas_preview_and_click_the_whole_current_display() {
        for pixels in [[640, 480], [1920, 1080]] {
            for windows in [
                Vec::new(),
                vec![PixelRect {
                    x: 40,
                    y: 50,
                    width: 120,
                    height: 90,
                }],
            ] {
                let ctx = egui::Context::default();
                let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0));
                let point = egui::pos2(600.0, 400.0);
                let mut selection = generated_selection(&ctx, pixels, [1, 1], windows);
                let frames = [
                    vec![],
                    vec![egui::Event::PointerMoved(point)],
                    vec![egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    vec![egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                ];
                for (index, events) in frames.into_iter().enumerate() {
                    let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(bounds), events, ..Default::default() }, |ui| {
                        let result = show(ui, &mut selection, true);
                        if index == 3 {
                            assert!(matches!(result, Some(Action::Select(rect)) if rect == PixelRect { x: 0, y: 0, width: pixels[0], height: pixels[1] }), "fallback must select all source pixels");
                        } else {
                            assert!(result.is_none());
                        }
                    });
                    output.textures_delta.clear();
                    assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == OVERLAY.highlight && rect.rect == bounds)).count(), 1, "the whole display is the only fallback target");
                }
            }
        }
    }

    #[test]
    fn hovering_identifies_the_front_window_and_a_click_selects_the_exact_preview() {
        let ctx = egui::Context::default();
        let front = PixelRect {
            x: 40,
            y: 50,
            width: 120,
            height: 90,
        };
        let mut selection = generated_selection(
            &ctx,
            [640, 480],
            [1, 1],
            vec![
                front,
                PixelRect {
                    x: 20,
                    y: 20,
                    width: 300,
                    height: 200,
                },
            ],
        );
        let point = egui::pos2(80.0, 80.0);
        for (frame, events) in [
            vec![egui::Event::PointerMoved(point)],
            vec![egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ]
        .into_iter()
        .enumerate()
        {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let result = show(ui, &mut selection, true);
                    if frame == 2 {
                        assert!(
                            matches!(result, Some(Action::Select(rect)) if rect == front),
                            "click must select the highlighted front window"
                        );
                    } else {
                        assert!(result.is_none());
                    }
                },
            );
            output.textures_delta.clear();
            if frame == 0 {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.rect == Rect::from_min_size(egui::pos2(40.0, 50.0), egui::vec2(120.0, 90.0)))), "hover must outline the selected window");
                assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == OVERLAY.highlight)).count(), 1, "only the recognized window may be highlighted");
            }
        }
    }

    #[test]
    fn dragging_from_a_recognized_window_uses_the_drag_rectangle_even_when_events_are_batched() {
        for batched in [false, true] {
            let ctx = egui::Context::default();
            let mut selection = generated_selection(
                &ctx,
                [640, 480],
                [1, 1],
                vec![PixelRect {
                    x: 40,
                    y: 50,
                    width: 120,
                    height: 90,
                }],
            );
            let start = egui::pos2(80.0, 80.0);
            let end = egui::pos2(200.0, 200.0);
            let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0));
            let frames = if batched {
                vec![
                    vec![egui::Event::PointerMoved(start)],
                    vec![
                        primary_button(start, true),
                        egui::Event::PointerMoved(end),
                        primary_button(end, false),
                    ],
                ]
            } else {
                vec![
                    vec![egui::Event::PointerMoved(start)],
                    vec![primary_button(start, true)],
                    vec![egui::Event::PointerMoved(end)],
                    vec![primary_button(end, false)],
                ]
            };
            let last = frames.len() - 1;
            for (index, events) in frames.into_iter().enumerate() {
                let (action, output) = selection_frame(&ctx, &mut selection, bounds, events);
                if index == last {
                    assert!(
                        matches!(
                            action,
                            Some(Action::Select(PixelRect {
                                x: 80,
                                y: 80,
                                width: 120,
                                height: 120
                            }))
                        ),
                        "drag must override window detection, batched={batched}"
                    );
                    let outlines: Vec<_> = output
                        .shapes
                        .iter()
                        .filter_map(|shape| match &shape.shape {
                            egui::Shape::Rect(rect)
                                if rect.stroke.color != Color32::TRANSPARENT =>
                            {
                                Some(rect.stroke.color)
                            }
                            _ => None,
                        })
                        .collect();
                    assert_eq!(
                        outlines,
                        vec![Color32::WHITE],
                        "dragging must show only the region outline"
                    );
                }
            }
        }
    }

    #[test]
    fn window_clicks_reject_changed_targets_secondary_buttons_and_unpaired_releases() {
        for (press, release, button, select) in [
            (
                Some(egui::pos2(80.0, 80.0)),
                egui::pos2(80.0, 80.0),
                egui::PointerButton::Primary,
                true,
            ),
            (
                Some(egui::pos2(39.0, 80.0)),
                egui::pos2(40.0, 80.0),
                egui::PointerButton::Primary,
                false,
            ),
            (
                Some(egui::pos2(40.0, 80.0)),
                egui::pos2(39.0, 80.0),
                egui::PointerButton::Primary,
                false,
            ),
            (
                Some(egui::pos2(80.0, 80.0)),
                egui::pos2(80.0, 80.0),
                egui::PointerButton::Secondary,
                false,
            ),
            (
                Some(egui::pos2(400.0, 300.0)),
                egui::pos2(400.0, 300.0),
                egui::PointerButton::Primary,
                true,
            ),
            (
                None,
                egui::pos2(80.0, 80.0),
                egui::PointerButton::Primary,
                false,
            ),
        ] {
            let ctx = egui::Context::default();
            let mut selection = generated_selection(
                &ctx,
                [640, 480],
                [1, 1],
                vec![
                    PixelRect {
                        x: 40,
                        y: 50,
                        width: 120,
                        height: 90,
                    },
                    PixelRect {
                        x: 20,
                        y: 20,
                        width: 300,
                        height: 200,
                    },
                ],
            );
            let mut events = vec![egui::Event::PointerMoved(press.unwrap_or(release))];
            if let Some(pos) = press {
                events.push(egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            events.push(egui::Event::PointerMoved(release));
            events.push(egui::Event::PointerButton {
                pos: release,
                button,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let result = show(ui, &mut selection, true);
                    assert_eq!(
                        matches!(result, Some(Action::Select(_))),
                        select,
                        "press={press:?}, release={release:?}, button={button:?}"
                    );
                },
            );
            output.textures_delta.clear();
            if select {
                assert_eq!(
                    output.platform_output.cursor_icon,
                    egui::CursorIcon::Default
                );
            }
        }
    }

    #[test]
    fn window_clicks_work_on_entering_another_display_at_every_ui_zoom() {
        for zoom in [1.0, 1.25, 2.0] {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom);
            let bounds =
                Rect::from_min_size(egui::pos2(13.0, 17.0), egui::vec2(320.0, 240.0) / zoom);
            let rect = PixelRect {
                x: 40,
                y: 50,
                width: 120,
                height: 90,
            };
            let mut selection = generated_selection(&ctx, [640, 480], [2, 2], vec![rect]);
            let point = bounds.min + egui::vec2(40.0, 40.0) / zoom;
            let events = vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_max(Pos2::ZERO, bounds.max)), events, ..Default::default() }, |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
                    assert!(matches!(show(ui, &mut selection, false), Some(Action::Select(selected)) if selected == rect));
                });
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn window_click_tolerance_allows_jitter_and_long_hold_tiny_selection() {
        for long_hold in [false, true] {
            let ctx = egui::Context::default();
            let duration = ctx.options(|options| options.input_options.max_click_duration);
            let window = PixelRect {
                x: 40,
                y: 50,
                width: 120,
                height: 90,
            };
            let mut selection = generated_selection(&ctx, [640, 480], [1, 1], vec![window]);
            let start = egui::pos2(80.0, 80.0);
            let end = start + egui::Vec2::splat(2.0);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let release_time = if long_hold {
                duration * 2.0
            } else {
                duration / 2.0
            };
            for (index, (time, events)) in [
                (0.0, vec![egui::Event::PointerMoved(start)]),
                (0.01, vec![button(start, true)]),
                (
                    0.01 + release_time,
                    vec![egui::Event::PointerMoved(end), button(end, false)],
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        time: Some(time),
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(640.0, 480.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let result = show(ui, &mut selection, true);
                        if index == 2 {
                            let expected = if long_hold {
                                PixelRect {
                                    x: 80,
                                    y: 80,
                                    width: 2,
                                    height: 2,
                                }
                            } else {
                                window
                            };
                            assert!(
                                matches!(result, Some(Action::Select(rect)) if rect == expected),
                                "long_hold={long_hold}"
                            );
                        } else {
                            assert!(result.is_none());
                        }
                    },
                );
                output.textures_delta.clear();
            }
        }
    }

    #[test]
    fn fractional_dpi_preserves_pixel_edges_in_both_drag_directions() {
        for scale in [1.25, 1.5, 1.75] {
            let ctx = egui::Context::default();
            let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(1024.0, 640.0) / scale);
            let mut selection = generated_selection(&ctx, [1024, 640], [1, 1], vec![]);
            ctx.set_zoom_factor(scale);
            let mut frame = |events| selection_frame(&ctx, &mut selection, bounds, events).0;
            let a = egui::pos2(364.0, 188.0) / scale;
            let b = egui::pos2(641.0, 266.0) / scale;
            let fractional = egui::pos2(640.75, 265.25) / scale;
            for (start, end) in [(a, b), (b, a), (a, fractional)] {
                frame(vec![egui::Event::PointerMoved(start)]);
                frame(vec![primary_button(start, true)]);
                let released = vec![egui::Event::PointerMoved(end), primary_button(end, false)];
                let Some(Action::Select(region)) = frame(released) else {
                    panic!("selection not delivered at {scale}x")
                };
                assert_eq!(
                    (region.x, region.y, region.width, region.height),
                    (364, 188, 277, 78),
                    "scale {scale}"
                );
            }
        }
    }

    #[test]
    fn blank_space_allows_direct_tiny_drags_without_first_exceeding_click_tolerance() {
        let ctx = egui::Context::default();
        let mut selection = generated_selection(&ctx, [640, 480], [1, 1], Vec::new());
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0));
        let start = egui::pos2(20.0, 20.0);
        let end = egui::pos2(22.0, 22.0);
        selection_frame(
            &ctx,
            &mut selection,
            bounds,
            vec![
                egui::Event::PointerMoved(start),
                primary_button(start, true),
            ],
        );
        let (action, _) = selection_frame(
            &ctx,
            &mut selection,
            bounds,
            vec![egui::Event::PointerMoved(end), primary_button(end, false)],
        );
        assert!(matches!(
            action,
            Some(Action::Select(PixelRect {
                x: 20,
                y: 20,
                width: 2,
                height: 2
            }))
        ));
    }

    #[test]
    fn nonempty_tiny_selections_are_allowed_at_each_dpi_and_ui_zoom() {
        for scale in [1.0_f32, 1.5, 2.0, 3.0] {
            for zoom in [1.0, 1.25, 2.0] {
                for size in [
                    egui::vec2(1.0 / scale, 20.0),
                    egui::vec2(20.0, 1.0 / scale),
                    egui::Vec2::splat(2.0),
                ] {
                    let ctx = egui::Context::default();
                    ctx.set_zoom_factor(zoom);
                    let bounds = Rect::from_min_size(Pos2::ZERO, egui::Vec2::splat(100.0 / zoom));
                    let mut selection =
                        generated_selection(&ctx, [(100.0 * scale) as u32; 2], [1, 1], Vec::new());
                    let start = egui::pos2(20.0, 20.0) / zoom;
                    let end = start + size / zoom;
                    // First pass the drag threshold, then return to the tiny selection.
                    for events in [
                        vec![egui::Event::PointerMoved(start)],
                        vec![primary_button(start, true)],
                        vec![egui::Event::PointerMoved(start + egui::Vec2::splat(30.0))],
                    ] {
                        selection_frame(&ctx, &mut selection, bounds, events);
                    }
                    let (_, dragging) = selection_frame(
                        &ctx,
                        &mut selection,
                        bounds,
                        vec![egui::Event::PointerMoved(end)],
                    );
                    let (action, released) = selection_frame(
                        &ctx,
                        &mut selection,
                        bounds,
                        vec![primary_button(end, false)],
                    );
                    for output in [dragging, released] {
                        assert!(
                            output.shapes.iter().any(|shape| matches!(
                                &shape.shape,
                                egui::Shape::Rect(rect) if rect.stroke.color == Color32::WHITE
                            )),
                            "scale={scale} zoom={zoom} size={size:?}"
                        );
                    }
                    assert!(
                        matches!(action, Some(Action::Select(_))),
                        "scale={scale} zoom={zoom} size={size:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn translated_selection_hint_wraps_inside_narrow_screens() {
        for locale in [crate::i18n::Locale::English, crate::i18n::Locale::Chinese] {
            for width in [180.0, 340.0, 1000.0] {
                let ctx = egui::Context::default();
                crate::i18n::set_locale(&ctx, locale);
                let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 600.0));
                let mut selection = generated_selection(&ctx, [2, 2], [1, 1], Vec::new());
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        ..Default::default()
                    },
                    |ui| {
                        show(ui, &mut selection, true);
                    },
                );
                output.textures_delta.clear();
                let shape = output.shapes.iter().find(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == locale.text(crate::i18n::Text::SelectionHelp))).expect("complete translated hint");
                assert!(
                    bounds
                        .expand(1.0)
                        .contains_rect(shape.shape.visual_bounding_rect())
                );
                assert!(
                    shape
                        .clip_rect
                        .expand(1.0)
                        .contains_rect(shape.shape.visual_bounding_rect())
                );
            }
        }
    }

    #[test]
    fn preview_outline_and_released_crop_share_the_native_pixel_grid() {
        let pixels = [2000, 1600];
        for (start, end, expected) in [
            (
                [100.5, 150.5],
                [400.5, 350.5],
                PixelRect {
                    x: 200,
                    y: 300,
                    width: 602,
                    height: 402,
                },
            ),
            (
                [400.5, 350.5],
                [100.5, 150.5],
                PixelRect {
                    x: 200,
                    y: 300,
                    width: 602,
                    height: 402,
                },
            ),
            (
                [400.5, 150.5],
                [100.5, 350.5],
                PixelRect {
                    x: 200,
                    y: 300,
                    width: 602,
                    height: 402,
                },
            ),
            (
                [100.5, 350.5],
                [400.5, 150.5],
                PixelRect {
                    x: 200,
                    y: 300,
                    width: 602,
                    height: 402,
                },
            ),
            (
                [500.5, 600.5],
                [1100.0, 900.0],
                PixelRect {
                    x: 1000,
                    y: 1200,
                    width: 1000,
                    height: 400,
                },
            ),
            (
                [100.5, 150.5],
                [-20.0, -30.0],
                PixelRect {
                    x: 0,
                    y: 0,
                    width: 202,
                    height: 302,
                },
            ),
        ] {
            for zoom in [1.0, 1.25] {
                let ctx = egui::Context::default();
                let bounds =
                    Rect::from_min_size(egui::pos2(13.0, 17.0), egui::vec2(1000.0, 800.0) / zoom);
                let start = bounds.min + egui::Vec2::from(start) / zoom;
                let end = bounds.min + egui::Vec2::from(end) / zoom;
                let mut selection = generated_selection(&ctx, pixels, [2, 2], Vec::new());
                let button = |pos, pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                let frames = [
                    vec![egui::Event::PointerMoved(start)],
                    vec![button(start, true)],
                    vec![egui::Event::PointerMoved(end)],
                    vec![button(end, false)],
                ];
                let expected_outline = Rect::from_min_size(
                    bounds.min + egui::vec2(expected.x as f32, expected.y as f32) / (2.0 * zoom),
                    egui::vec2(expected.width as f32, expected.height as f32) / (2.0 * zoom),
                );
                for (frame, events) in frames.into_iter().enumerate() {
                    let mut output = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(Rect::from_min_max(Pos2::ZERO, bounds.max)),
                        events,
                        ..Default::default()
                    }, |ui| {
                        ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
                            let action = show(ui, &mut selection, true);
                            if frame == 3 {
                                assert!(matches!(action, Some(Action::Select(rect)) if rect == expected), "released crop must match source grid, zoom={zoom}");
                            }
                        });
                    });
                    output.textures_delta.clear();
                    if frame >= 2 {
                        let outline = output
                            .shapes
                            .iter()
                            .find_map(|shape| match &shape.shape {
                                egui::Shape::Rect(rect) if rect.stroke.color == Color32::WHITE => {
                                    Some(rect.rect)
                                }
                                _ => None,
                            })
                            .expect("selection outline");
                        assert!(outline.min.distance(expected_outline.min) < 0.001);
                        assert!(outline.max.distance(expected_outline.max) < 0.001);
                    }
                }
            }
        }
    }

    #[test]
    fn completing_or_cancelling_selection_restores_the_cursor() {
        for cancel in [false, true] {
            let ctx = egui::Context::default();
            let mut selection = generated_selection(&ctx, [640, 480], [1, 1], Vec::new());
            let start = egui::pos2(40.0, 60.0);
            let end = egui::pos2(220.0, 180.0);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let last_event = if cancel {
                egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }
            } else {
                button(end, false)
            };
            let frames = [
                vec![egui::Event::PointerMoved(start)],
                vec![button(start, true)],
                vec![egui::Event::PointerMoved(end)],
                vec![last_event],
            ];
            for (index, events) in frames.into_iter().enumerate() {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(640.0, 480.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let action = show(ui, &mut selection, true);
                        if index == 3 {
                            assert!(matches!(
                                (&action, cancel),
                                (Some(Action::Cancel), true) | (Some(Action::Select(_)), false)
                            ));
                        }
                    },
                );
                output.textures_delta.clear();
                assert_eq!(
                    output.platform_output.cursor_icon,
                    if index == 3 {
                        egui::CursorIcon::Default
                    } else {
                        egui::CursorIcon::Crosshair
                    }
                );
            }
        }
    }

    #[test]
    fn unselected_displays_are_dimmed_without_screen_outlines() {
        let ctx = egui::Context::default();
        let mut selection = generated_selection(&ctx, [2, 2], [1, 1], Vec::new());
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0));
        for active in [true, false] {
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    events: vec![egui::Event::PointerMoved(egui::pos2(-1.0, -1.0))],
                    ..Default::default()
                },
                |ui| {
                    show(ui, &mut selection, active);
                },
            );
            frame.textures_delta.clear();
            let backdrop: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.rect == bounds => Some(rect),
                    _ => None,
                })
                .collect();
            assert_eq!(
                backdrop.len(),
                1,
                "all unselected displays must have one dimmed backdrop"
            );
            assert!(backdrop[0].fill.a() > 0);
            assert_eq!(
                backdrop[0].stroke.color,
                Color32::TRANSPARENT,
                "a screen border must never compete with the target"
            );
            assert_eq!(
                frame.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .iter()
                    .any(|command| { matches!(command, egui::ViewportCommand::Focus) }),
                active,
                "inactive displays must not steal keyboard focus"
            );
        }
        let mut frame = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events: vec![egui::Event::PointerMoved(egui::pos2(50.0, 50.0))],
                ..Default::default()
            },
            |ui| {
                assert!(matches!(
                    show(ui, &mut selection, false),
                    Some(Action::Activate)
                ));
            },
        );
        frame.textures_delta.clear();
        assert!(frame.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == selection.texture.id())
        }), "switching displays must not clear the frozen desktop");
    }
}
