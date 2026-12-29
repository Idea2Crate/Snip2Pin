use std::cell::RefCell;

use super::*;
use crate::pin::TextRecognition;
use egui::{Event, FullOutput, Modifiers, PointerButton, Vec2, emath::GuiRounding};

mod editing;
mod gestures;
mod keyboard;
mod transformations;

#[test]
fn image_text_hover_explains_option_and_locked_pins_select_without_it() {
    use crate::i18n::{self, Text};
    use crate::pin::{ImageText, PinBitmap, TextLine, TextSpan};
    use std::sync::Arc;

    let ctx = egui::Context::default();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    ctx.global_style_mut(|style| style.interaction.tooltip_delay = 0.0);
    let texture = texture(&ctx);
    let bitmap = PinBitmap::with_texture(
        Arc::new(egui::ColorImage::filled(
            texture.resolution(),
            Color32::WHITE,
        )),
        texture,
    );
    let locked = std::cell::Cell::new(false);
    let point = egui::pos2(41.0, 48.0);
    let end = egui::pos2(59.0, 48.0);
    let cell = |left, right| Rect::from_min_max(egui::pos2(left, 0.3), egui::pos2(right, 0.5));
    let recognized = "Hello, 世界";
    bitmap.finish_recognition(Some(ImageText(vec![TextLine {
        text: recognized.into(),
        bounds: cell(0.20, 0.50),
        spans: vec![TextSpan {
            bytes: 0..recognized.len(),
            bounds: cell(0.20, 0.50),
        }],
    }])));
    publish_image_text(&ctx, 7, &bitmap);
    let hint_text = Text::SelectImageTextHint
        .with("Option")
        .render(i18n::locale(&ctx));
    let time = std::cell::Cell::new(0.0);
    let frame = |mut events: Vec<Event>, modifiers| {
        time.set(time.get() + 0.04);
        events.insert(0, Event::ModifiersChanged(modifiers));
        let actions = RefCell::new(Vec::new());
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                time: Some(time.get()),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 120.0))),
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                let dispatch = |action| actions.borrow_mut().push(action);
                show(
                    ui,
                    7,
                    &bitmap.texture,
                    Interaction {
                        locked: locked.get(),
                        focused: true,
                        ..Default::default()
                    },
                    &dispatch,
                    |command| ctx.send_viewport_cmd(command),
                );
                route_clipboard(ui, Some((7, locked.get())), None, &dispatch);
            },
        );
        output.textures_delta.clear();
        let moved = output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag);
        let hint = output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.text() == hint_text)
        });
        (
            actions.into_inner(),
            moved,
            output.platform_output.cursor_icon,
            hint,
        )
    };
    let press = |pressed, pos, modifiers| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    };
    let assert_selection = |actions: &[Action], expected| {
        let [Action::CopyImageText { id, selection }] = actions else {
            panic!("expected a copy of the selected text, got {actions:?}");
        };
        assert_eq!(*id, 7);
        let mut copied = None;
        copy_image_text(
            &ctx,
            *id,
            &bitmap,
            selection.as_ref(),
            &mut Default::default(),
            |text| {
                copied = Some(text);
                Ok::<_, std::convert::Infallible>(())
            },
        )
        .unwrap();
        assert_eq!(copied.as_deref(), Some(expected));
    };
    frame(vec![], Modifiers::NONE);
    frame(vec![Event::PointerMoved(point)], Modifiers::NONE);
    let (_, _, cursor, hint) = frame(vec![], Modifiers::NONE);
    assert_eq!(cursor, egui::CursorIcon::Text);
    assert!(hint, "hovering recognized text explains the Option gesture");
    assert!(frame(vec![press(true, point, Modifiers::NONE)], Modifiers::NONE).1);
    frame(vec![press(false, point, Modifiers::NONE)], Modifiers::NONE);

    let (_, moved, cursor, hint) = frame(vec![press(true, point, Modifiers::ALT)], Modifiers::ALT);
    assert!(!moved);
    assert_eq!(cursor, egui::CursorIcon::Text);
    assert!(!hint, "the tooltip disappears during selection");
    assert!(!frame(vec![Event::PointerMoved(end)], Modifiers::NONE).1);
    frame(vec![press(false, end, Modifiers::NONE)], Modifiers::NONE);
    publish_image_text(&ctx, 7, &bitmap);
    assert_selection(&frame(vec![Event::Copy], Modifiers::COMMAND).0, "Hel");
    assert!(frame(vec![press(true, point, Modifiers::NONE)], Modifiers::NONE).1);
    frame(vec![press(false, point, Modifiers::NONE)], Modifiers::NONE);
    assert_eq!(
        frame(vec![Event::Copy], Modifiers::COMMAND).0,
        vec![Action::TransferImage { id: 7, cut: false }]
    );

    locked.set(true);
    frame(vec![Event::PointerMoved(point)], Modifiers::NONE);
    let (_, _, cursor, hint) = frame(vec![], Modifiers::NONE);
    assert_eq!(cursor, egui::CursorIcon::Text);
    assert!(!hint, "locked pins do not require Option");
    let (actions, moved, _, _) = frame(vec![press(true, point, Modifiers::NONE)], Modifiers::NONE);
    assert!(
        actions.is_empty() && !moved,
        "selecting text must not show the unlock hint"
    );
    frame(vec![Event::PointerMoved(end)], Modifiers::NONE);
    frame(vec![press(false, end, Modifiers::NONE)], Modifiers::NONE);
    assert_selection(&frame(vec![Event::Copy], Modifiers::COMMAND).0, "Hel");

    time.set(time.get() + 1.0);
    let word = egui::pos2(57.0, point.y);
    frame(vec![Event::PointerMoved(word)], Modifiers::NONE);
    let click = |point| {
        assert!(
            frame(vec![press(true, point, Modifiers::NONE)], Modifiers::NONE)
                .0
                .is_empty()
        );
        frame(vec![press(false, point, Modifiers::NONE)], Modifiers::NONE);
    };
    click(word);
    click(word);
    assert_selection(&frame(vec![Event::Copy], Modifiers::COMMAND).0, "Hello");
    click(word);
    assert_selection(&frame(vec![Event::Copy], Modifiers::COMMAND).0, recognized);

    time.set(time.get() + 1.0);
    let ideograph = egui::pos2(96.0, point.y);
    frame(vec![Event::PointerMoved(ideograph)], Modifiers::NONE);
    click(ideograph);
    click(ideograph);
    assert_selection(&frame(vec![Event::Copy], Modifiers::COMMAND).0, "界");

    time.set(time.get() + 1.0);
    frame(vec![Event::PointerMoved(word)], Modifiers::NONE);
    let triple = (0..3)
        .flat_map(|_| {
            [
                press(true, word, Modifiers::NONE),
                press(false, word, Modifiers::NONE),
            ]
        })
        .collect();
    frame(triple, Modifiers::NONE);
    assert_selection(&frame(vec![Event::Copy], Modifiers::COMMAND).0, recognized);

    let blank = egui::pos2(130.0, 48.0);
    frame(vec![Event::PointerMoved(blank)], Modifiers::NONE);
    assert_eq!(
        frame(vec![press(true, blank, Modifiers::NONE)], Modifiers::NONE).0,
        vec![Action::UnlockHint(7)]
    );
}

fn image(ui: &mut egui::Ui, id: u64, texture: &TextureHandle, events: &dyn Fn(Action)) {
    let ctx = ui.ctx().clone();
    show(
        ui,
        id,
        texture,
        Interaction {
            // Mouse-only fixtures omit viewport focus; explicit focus tests take priority.
            focused: ui.input(|input| input.viewport().focused.unwrap_or(true)),
            ..Default::default()
        },
        events,
        |command| ctx.send_viewport_cmd(command),
    );
}

#[test]
fn escape_is_routed_only_to_the_focused_pin_when_input_is_enabled() {
    for enabled in [false, true] {
        for focused in [false, true] {
            let ctx = egui::Context::default();
            let texture = texture(&ctx);
            let input = egui::RawInput {
                events: vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            };
            let actions = RefCell::new(Vec::new());
            let mut output = ctx.run_ui(input, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    show(
                        ui,
                        7,
                        &texture,
                        Interaction {
                            focused,
                            ..Default::default()
                        },
                        &|action| actions.borrow_mut().push(action),
                        |_| panic!("Escape never changes geometry"),
                    );
                });
            });
            output.textures_delta.clear();
            assert_eq!(
                actions.into_inner(),
                if enabled && focused {
                    vec![Action::Escape(7)]
                } else {
                    vec![]
                }
            );
        }
    }
}

fn pointer(point: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: point,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn locked_drag_after_a_long_hold_refreshes_only_on_real_movement() {
    for size in [egui::vec2(320.0, 180.0), egui::vec2(50.0, 33.0)] {
        check_locked_drag_refresh(size);
    }
}

fn check_locked_drag_refresh(size: Vec2) {
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let bounds = Rect::from_min_size(Pos2::ZERO, size);
    let origin = bounds.center();
    let actions = RefCell::new(Vec::new());
    for (time, events, expected) in [
        (0.0, vec![Event::PointerMoved(origin)], 0),
        (0.1, vec![pointer(origin, true)], 1),
        (1.9, vec![], 0),
        (
            2.0,
            vec![Event::PointerMoved(origin + egui::vec2(20.0, 0.0))],
            1,
        ),
        (2.1, vec![Event::PointerMoved(egui::pos2(400.0, 200.0))], 1),
        (2.2, vec![], 0),
        (2.3, vec![pointer(egui::pos2(400.0, 200.0), false)], 0),
        (2.4, vec![Event::PointerMoved(origin)], 0),
    ] {
        actions.borrow_mut().clear();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                show(
                    ui,
                    7,
                    &texture,
                    Interaction {
                        locked: true,
                        ..Default::default()
                    },
                    &|action| actions.borrow_mut().push(action),
                    |_| panic!("locked drag cannot move the window"),
                );
                if time == 2.0 && ui.ctx().current_pass_index() == 0 {
                    ui.ctx()
                        .request_discard("same movement must not dispatch twice");
                }
            },
        );
        output.textures_delta.clear();
        assert_eq!(
            *actions.borrow(),
            vec![Action::UnlockHint(7); expected],
            "time={time}"
        );
    }
}

#[test]
fn locked_pin_hint_is_not_painted_inside_the_image_viewport() {
    for released in [false, true] {
        check_locked_pin_hint(released);
    }
}

fn check_locked_pin_hint(released: bool) {
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(160.0, 80.0));
    let actions = RefCell::new(Vec::new());
    for frame in 0..3 {
        let point = bounds.center();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events: if frame == 1 {
                    let mut events = vec![Event::PointerMoved(point), pointer(point, true)];
                    if released {
                        events.push(pointer(point, false));
                    }
                    events
                } else {
                    vec![Event::PointerMoved(point)]
                },
                time: Some(frame as f64),
                ..Default::default()
            },
            |ui| {
                show(
                    ui,
                    7,
                    &texture,
                    Interaction {
                        locked: true,
                        ..Default::default()
                    },
                    &|action| actions.borrow_mut().push(action),
                    |_| panic!("locked input never starts a native gesture"),
                );
                if frame == 1 && ui.ctx().current_pass_index() == 0 {
                    ui.ctx()
                        .request_discard("repeat the same input without repeating its hint");
                }
            },
        );
        output.textures_delta.clear();
        assert!(
            output
                .shapes
                .iter()
                .all(|shape| !matches!(&shape.shape, egui::Shape::Text(_))),
            "a screen-level recovery hint must not be clipped inside a tiny image window"
        );
    }
    assert_eq!(*actions.borrow(), [Action::UnlockHint(7)]);
}

#[test]
fn a_released_press_never_starts_a_late_native_drag_or_resize() {
    {
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0));
        for point in [bounds.center(), egui::pos2(1.0, 80.0)] {
            let ctx = egui::Context::default();
            let texture = texture(&ctx);
            paint_image(
                &ctx,
                &texture,
                bounds,
                vec![Event::PointerMoved(point)],
                0.0,
                false,
            );
            let (output, actions) = paint_image(
                &ctx,
                &texture,
                bounds,
                vec![pointer(point, true), pointer(point, false)],
                0.1,
                true,
            );
            assert!(commands(&output).is_empty());
            assert!(actions.is_empty());
        }
    }
}

fn texture(ctx: &egui::Context) -> TextureHandle {
    ctx.load_texture(
        "generated-pin",
        egui::ColorImage::filled([2, 2], Color32::WHITE),
        egui::TextureOptions::NEAREST,
    )
}

fn commands(output: &FullOutput) -> &[ViewportCommand] {
    &output.viewport_output[&egui::ViewportId::ROOT].commands
}

fn assert_no_geometry(output: &FullOutput) {
    assert!(
        commands(output).iter().all(|command| !matches!(
            command,
            ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
        )),
        "the view delegates gestures and never corrects native geometry"
    );
}

fn paint_image(
    ctx: &egui::Context,
    texture: &TextureHandle,
    bounds: Rect,
    events: Vec<Event>,
    time: f64,
    multipass: bool,
) -> (FullOutput, Vec<Action>) {
    let actions = RefCell::new(Vec::new());
    let mut input = egui::RawInput {
        screen_rect: Some(bounds),
        events,
        time: Some(time),
        ..Default::default()
    };
    // A viewport's desktop position is irrelevant to local image painting.
    // Deliberately keep this different from the observed content size.
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .inner_rect = Some(Rect::from_min_size(
        egui::pos2(700.0, 500.0),
        egui::vec2(90.0, 60.0),
    ));
    let mut output = ctx.run_ui(input, |ui| {
        image(ui, 7, texture, &|action| actions.borrow_mut().push(action));
        if multipass && ui.ctx().current_pass_index() == 0 {
            ui.ctx()
                .request_discard("exercise repeated native layout pass");
        }
    });
    output.textures_delta.clear();
    assert_no_geometry(&output);
    (output, actions.into_inner())
}

fn image_mesh(output: &FullOutput, texture: &TextureHandle) -> Rect {
    output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id == texture.id() => {
                let bounds = mesh.calc_bounds();
                // The renderer snaps the scissor to pixels, but samples the mesh as drawn.
                let clip = shape.clip_rect.round_to_pixels(output.pixels_per_point);
                assert!(clip.contains_rect(bounds));
                Some(bounds)
            }
            _ => None,
        })
        .expect("image mesh")
}

#[test]
fn image_follows_observed_bounds_even_after_discarded_passes() {
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    for (index, size) in [
        egui::vec2(240.0, 160.0),
        egui::vec2(560.0, 90.0),
        egui::vec2(32.0, 380.0),
        egui::vec2(3.0, 3.0),
    ]
    .into_iter()
    .enumerate()
    {
        let bounds = Rect::from_min_size(Pos2::ZERO, size);
        let (output, actions) = paint_image(&ctx, &texture, bounds, vec![], index as f64, true);
        assert_eq!(output.platform_output.num_completed_passes, 2);
        assert_eq!(image_mesh(&output, &texture), bounds);
        assert!(actions.is_empty());
    }
}

#[test]
fn pin_texture_covers_exact_pixels_at_fractional_scale() {
    for scale in [1.25, 1.5, 1.75] {
        let ctx = egui::Context::default();
        ctx.options_mut(|options| options.zoom_factor = scale);
        let texture = texture(&ctx);
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(329.0, 76.0) / scale);
        let (output, _) = paint_image(&ctx, &texture, bounds, vec![], 0.0, true);
        assert_eq!(image_mesh(&output, &texture), bounds, "scale {scale}");
    }
}

#[test]
fn body_press_requests_system_drag_once_without_position_updates() {
    {
        let ctx = egui::Context::default();
        let texture = texture(&ctx);
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0));
        let press = bounds.center();
        paint_image(
            &ctx,
            &texture,
            bounds,
            vec![Event::PointerMoved(press)],
            0.0,
            false,
        );
        let (output, _) = paint_image(
            &ctx,
            &texture,
            bounds,
            vec![pointer(press, true)],
            0.1,
            true,
        );
        assert_eq!(commands(&output), &[ViewportCommand::StartDrag]);
        let (output, _) = paint_image(
            &ctx,
            &texture,
            bounds,
            vec![Event::PointerMoved(press + egui::vec2(40.0, 20.0))],
            0.2,
            false,
        );
        assert!(commands(&output).is_empty());
        assert_eq!(image_mesh(&output, &texture), bounds);
    }
}

#[test]
fn image_double_clicks_do_not_close_but_escape_does() {
    {
        let ctx = egui::Context::default();
        let texture = texture(&ctx);
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0));
        let point = bounds.center();
        paint_image(
            &ctx,
            &texture,
            bounds,
            vec![Event::PointerMoved(point)],
            0.0,
            false,
        );
        for (index, pressed) in [true, false, true, false, true, false]
            .into_iter()
            .enumerate()
        {
            let (_, actions) = paint_image(
                &ctx,
                &texture,
                bounds,
                vec![pointer(point, pressed)],
                (index + 1) as f64 * 0.05,
                true,
            );
            assert!(
                actions.is_empty(),
                "image clicks must never close a pin: {actions:?}"
            );
        }
        let (_, actions) = paint_image(
            &ctx,
            &texture,
            bounds,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            1.0,
            true,
        );
        assert_eq!(actions, [Action::Escape(7)]);
    }
}

#[test]
fn body_press_batched_with_motion_uses_its_actual_origin() {
    {
        let ctx = egui::Context::default();
        let texture = texture(&ctx);
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0));
        let point = bounds.center();
        paint_image(
            &ctx,
            &texture,
            bounds,
            vec![Event::PointerMoved(point)],
            0.0,
            false,
        );
        let (output, _) = paint_image(
            &ctx,
            &texture,
            bounds,
            vec![
                pointer(point, true),
                Event::PointerMoved(bounds.max + Vec2::splat(40.0)),
            ],
            0.1,
            false,
        );
        assert_eq!(commands(&output), &[ViewportCommand::StartDrag]);
    }
}

fn secondary(point: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: point,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn menu_item(output: &FullOutput, label: &str) -> Pos2 {
    output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(Rect::from_min_size(text.pos, text.galley.size()).center())
            }
            _ => None,
        })
        .expect("menu item")
}

#[test]
fn fallback_menu_fits_both_languages_and_disables_locked_pin_actions() {
    use crate::i18n::{Locale, Text, set_locale};
    use egui::os::OperatingSystem;

    for (locale, os, copy_shortcut) in [
        (Locale::Chinese, OperatingSystem::Mac, "⌘C"),
        (Locale::English, OperatingSystem::Windows, "Ctrl+C"),
    ] {
        for locked in [false, true] {
            let ctx = egui::Context::default();
            ctx.set_os(os);
            set_locale(&ctx, locale);
            MenuInput::open(&ctx, 7, None);
            let bounds = Rect::from_min_size(Pos2::ZERO, MENU_SIZE);
            let actions = RefCell::new(Vec::new());
            let paint = |events| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let selected = fallback_menu(ui, 7, locked, &TextRecognition::Queued);
                        actions.borrow_mut().extend(selected);
                    },
                );
                output.textures_delta.clear();
                output
            };
            let page = || {
                let output = paint(vec![]);
                for shape in &output.shapes {
                    if let egui::Shape::Text(text) = &shape.shape {
                        assert!(!text.galley.elided, "{}", text.galley.text());
                        let text_bounds = shape.shape.visual_bounding_rect();
                        assert!(
                            bounds.contains_rect(text_bounds),
                            "{locale:?}, {text_bounds:?}"
                        );
                        assert!(shape.clip_rect.contains_rect(text_bounds));
                    }
                }
                output
            };
            let click = |point| {
                for event in [
                    Event::PointerMoved(point),
                    pointer(point, true),
                    pointer(point, false),
                ] {
                    assert!(commands(&paint(vec![event])).is_empty());
                }
                actions.take()
            };

            let primary = page();
            assert!(bounds.contains(menu_item(&primary, copy_shortcut)));
            let mut previous_y = bounds.top();
            for (label, expected) in [
                (
                    Text::Copy,
                    Some(Action::TransferImage { id: 7, cut: false }),
                ),
                (
                    if locked { Text::Unlock } else { Text::Lock },
                    Some(Action::ToggleLock(7)),
                ),
                (Text::Close, (!locked).then_some(Action::ClosePin(7))),
            ] {
                let point = menu_item(&primary, locale.text(label));
                assert!(point.y > previous_y);
                previous_y = point.y;
                assert_eq!(click(point).as_slice(), expected.as_slice());
            }
            let more = menu_item(&primary, locale.text(Text::MoreActions));
            assert!(click(more).is_empty());
            let secondary = page();
            assert!(bounds.contains(menu_item(&secondary, locale.text(Text::Paste))));
            let restore = menu_item(&secondary, locale.text(Text::RestoreSize));
            let expected = (!locked).then(|| Action::Zoom(7, vec![Zoom::Original]));
            assert_eq!(click(restore).as_slice(), expected.as_slice());

            MenuInput::close(&ctx);
            assert!(page().shapes.is_empty());
            MenuInput::open(&ctx, 7, None);
            assert!(bounds.contains(menu_item(&page(), locale.text(Text::MoreActions))));
        }
    }
}

#[test]
fn wheel_units_and_precision_are_independent_of_ui_zoom() {
    for zoom in [1.0, 1.25, 2.0] {
        for fast in [false, true] {
            for unit in [
                egui::MouseWheelUnit::Line,
                egui::MouseWheelUnit::Point,
                egui::MouseWheelUnit::Page,
            ] {
                let ctx = egui::Context::default();
                ctx.set_zoom_factor(zoom);
                let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
                warmup.textures_delta.clear();
                let line = ctx.options(|options| options.input_options.line_scroll_speed);
                let delta = match unit {
                    egui::MouseWheelUnit::Line => 1.0,
                    egui::MouseWheelUnit::Point => line / zoom,
                    egui::MouseWheelUnit::Page => line / 160.0,
                };
                let texture = texture(&ctx);
                let actions = RefCell::new(Vec::new());
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(240.0, 160.0) / zoom,
                        )),
                        events: vec![
                            Event::PointerMoved(egui::pos2(40.0, 40.0) / zoom),
                            Event::MouseWheel {
                                source: egui::MouseWheelSource::Unknown,
                                unit,
                                delta: egui::vec2(0.0, delta),
                                phase: egui::TouchPhase::Move,
                                modifiers: if fast {
                                    Modifiers::SHIFT
                                } else {
                                    Modifiers::NONE
                                },
                            },
                        ],
                        ..Default::default()
                    },
                    |ui| {
                        show(
                            ui,
                            7,
                            &texture,
                            Interaction::default(),
                            &|action| actions.borrow_mut().push(action),
                            |command| ctx.send_viewport_cmd(command),
                        );
                    },
                );
                output.textures_delta.clear();
                assert_no_geometry(&output);
                let actions = actions.into_inner();
                if unit == egui::MouseWheelUnit::Point {
                    assert!(actions.is_empty());
                    continue;
                }
                let [Action::Zoom(7, commands)] = actions.as_slice() else {
                    panic!("expected one wheel adjustment: {actions:?}")
                };
                let [Zoom::At { factor, .. }] = commands.as_slice() else {
                    panic!("expected one scale: {commands:?}")
                };
                let expected = if fast { 1.25 } else { 1.01 };
                assert!(
                    (factor - expected).abs() < 0.00001,
                    "zoom={zoom} unit={unit:?} fast={fast} factor={factor}"
                );
            }
        }
    }
}

#[test]
fn wheel_batches_preserve_reset_order_and_ignore_reserved_or_excluded_input() {
    for blocked in [
        "none",
        "reset",
        "ctrl",
        "command",
        "alt",
        "drag",
        "horizontal",
        "cancel",
        "editing",
    ] {
        let ctx = egui::Context::default();
        let texture = texture(&ctx);
        let actions = RefCell::new(Vec::new());
        let point = egui::pos2(40.0, 40.0);
        let modifiers = match blocked {
            "ctrl" => Modifiers::CTRL,
            "command" => Modifiers::COMMAND,
            "alt" => Modifiers::ALT,
            _ => Modifiers::NONE,
        };
        let wheel = || Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Line,
            delta: match blocked {
                "horizontal" => egui::vec2(1.0, 0.0),
                _ => egui::vec2(0.0, 0.5),
            },
            phase: if blocked == "cancel" {
                egui::TouchPhase::Cancel
            } else {
                egui::TouchPhase::Move
            },
            modifiers,
        };
        let mut events = vec![Event::PointerMoved(point)];
        if blocked == "drag" {
            events.push(pointer(point, true));
        }
        events.extend([wheel(), wheel()]);
        if blocked == "reset" {
            events.push(Event::Key {
                key: egui::Key::Num0,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            events.push(wheel());
        }
        let mut name = "pin".to_owned();
        if blocked == "editing" {
            let mut warmup = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0))),
                    ..Default::default()
                },
                |ui| {
                    ui.add(egui::TextEdit::singleline(&mut name))
                        .request_focus();
                },
            );
            warmup.textures_delta.clear();
        }
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0))),
                events,
                ..Default::default()
            },
            |ui| {
                if blocked == "editing" {
                    ui.add(egui::TextEdit::singleline(&mut name))
                        .request_focus();
                }
                show(
                    ui,
                    7,
                    &texture,
                    Interaction {
                        focused: blocked == "reset",
                        ..Default::default()
                    },
                    &|action| actions.borrow_mut().push(action),
                    |_| {},
                );
                if ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("wheel events batch once");
                }
            },
        );
        output.textures_delta.clear();
        assert_no_geometry(&output);
        let actions = actions.into_inner();
        if blocked == "none" {
            assert!(
                matches!(actions.as_slice(), [Action::Zoom(7, commands)] if matches!(commands.as_slice(), [Zoom::At { factor, .. }] if (*factor - 1.01).abs() < 0.00001))
            );
        } else if blocked == "reset" {
            assert!(
                matches!(actions.as_slice(), [Action::Zoom(7, commands)] if matches!(commands.as_slice(), [Zoom::At { factor: before, .. }, Zoom::Original, Zoom::At { factor: after, .. }] if (*before - 1.01).abs() < 0.00001 && (*after - 1.01_f32.sqrt()).abs() < 0.00001))
            );
        } else if blocked == "ctrl" {
            assert!(
                matches!(actions.as_slice(), [Action::Zoom(7, commands)] if matches!(commands.as_slice(), [Zoom::At { factor, .. }] if *factor > 1.0))
            );
        } else {
            assert!(actions.is_empty(), "blocked={blocked}: {actions:?}");
        }
    }
}

#[test]
fn wheel_zoom_tracks_hover_without_requiring_keyboard_focus() {
    for focused in [false, true] {
        for locked in [false, true] {
            for hovering in [false, true] {
                let ctx = egui::Context::default();
                let texture = texture(&ctx);
                let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0));
                let actions = RefCell::new(Vec::new());
                let mut input = egui::RawInput {
                    screen_rect: Some(bounds),
                    events: vec![
                        Event::PointerMoved(if hovering {
                            bounds.center()
                        } else {
                            bounds.max + Vec2::splat(10.0)
                        }),
                        Event::MouseWheel {
                            source: egui::MouseWheelSource::Unknown,
                            unit: egui::MouseWheelUnit::Line,
                            delta: egui::vec2(0.0, 1.0),
                            phase: egui::TouchPhase::Move,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .focused = Some(focused);
                let mut output = ctx.run_ui(input, |ui| {
                    show(
                        ui,
                        7,
                        &texture,
                        Interaction {
                            locked,
                            ..Default::default()
                        },
                        &|action| actions.borrow_mut().push(action),
                        |command| ctx.send_viewport_cmd(command),
                    );
                    if ui.ctx().current_pass_index() == 0 {
                        ui.ctx().request_discard("wheel dispatch must happen once");
                    }
                });
                output.textures_delta.clear();
                assert_no_geometry(&output);
                let actions = actions.into_inner();
                assert_eq!(actions.len(), usize::from(hovering && !locked));
                if hovering && !locked {
                    assert!(
                        matches!(&actions[0], Action::Zoom(7, commands) if commands.len() == 1)
                    );
                }
            }
        }
    }
}

#[test]
fn shift_arrow_taps_accumulate_fast_movement_once() {
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let actions = RefCell::new(Vec::new());
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0))),
        events: [egui::Key::ArrowRight, egui::Key::ArrowRight]
            .into_iter()
            .flat_map(|key| {
                [true, false].map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::SHIFT,
                })
            })
            .collect(),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        show(
            ui,
            7,
            &texture,
            Interaction {
                focused: true,
                ..Default::default()
            },
            &|action| actions.borrow_mut().push(action),
            |command| ctx.send_viewport_cmd(command),
        );
        if ui.ctx().current_pass_index() == 0 {
            ui.ctx().request_discard("fast keys dispatch once");
        }
    });
    output.textures_delta.clear();
    assert_no_geometry(&output);
    assert_eq!(actions.into_inner(), vec![Action::Move(7, [100, 0])]);
}

#[test]
fn keyboard_zoom_and_movement_require_focus_and_an_unlocked_pin() {
    for focused in [false, true] {
        for locked in [false, true] {
            {
                for (key, expected) in [
                    (egui::Key::Plus, Action::Zoom(7, vec![Zoom::In])),
                    (egui::Key::Equals, Action::Zoom(7, vec![Zoom::In])),
                    (egui::Key::Minus, Action::Zoom(7, vec![Zoom::Out])),
                    (egui::Key::Num0, Action::Zoom(7, vec![Zoom::Original])),
                    (egui::Key::ArrowLeft, Action::Move(7, [-1, 0])),
                    (egui::Key::ArrowRight, Action::Move(7, [1, 0])),
                    (egui::Key::ArrowUp, Action::Move(7, [0, -1])),
                    (egui::Key::ArrowDown, Action::Move(7, [0, 1])),
                ] {
                    let ctx = egui::Context::default();
                    let texture = texture(&ctx);
                    let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(1.0, 120.0));
                    let actions = RefCell::new(Vec::new());
                    let input = egui::RawInput {
                        screen_rect: Some(bounds),
                        events: vec![Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        }],
                        ..Default::default()
                    };
                    let mut output = ctx.run_ui(input, |ui| {
                        show(
                            ui,
                            7,
                            &texture,
                            Interaction {
                                locked,
                                focused,
                                ..Default::default()
                            },
                            &|action| actions.borrow_mut().push(action),
                            |command| ctx.send_viewport_cmd(command),
                        );
                        if ui.ctx().current_pass_index() == 0 {
                            ui.ctx()
                                .request_discard("keyboard actions must dispatch once");
                        }
                    });
                    output.textures_delta.clear();
                    assert_no_geometry(&output);
                    assert_eq!(image_mesh(&output, &texture), bounds);
                    assert_eq!(texture.resolution(), [2, 2]);
                    assert_eq!(
                        actions.into_inner(),
                        if focused && !locked {
                            vec![expected]
                        } else {
                            vec![]
                        }
                    );
                }
            }
        }
    }
}

#[test]
fn keyboard_commands_batch_in_order_and_cancel_movement_once_across_passes() {
    for (keys, expected) in [
        (
            [egui::Key::Plus, egui::Key::Plus],
            vec![Action::Zoom(7, vec![Zoom::In, Zoom::In])],
        ),
        (
            [egui::Key::Num0, egui::Key::Plus],
            vec![Action::Zoom(7, vec![Zoom::Original, Zoom::In])],
        ),
        (
            [egui::Key::ArrowRight, egui::Key::ArrowRight],
            vec![Action::Move(7, [2, 0])],
        ),
        (
            [egui::Key::ArrowLeft, egui::Key::ArrowDown],
            vec![Action::Move(7, [-1, 1])],
        ),
        ([egui::Key::ArrowLeft, egui::Key::ArrowRight], vec![]),
        ([egui::Key::ArrowUp, egui::Key::ArrowDown], vec![]),
        (
            [egui::Key::Num0, egui::Key::ArrowRight],
            vec![
                Action::Zoom(7, vec![Zoom::Original]),
                Action::Move(7, [1, 0]),
            ],
        ),
    ] {
        let ctx = egui::Context::default();
        let texture = texture(&ctx);
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(1.0, 120.0));
        let actions = RefCell::new(Vec::new());
        let events = keys
            .into_iter()
            .flat_map(|key| {
                [true, false].map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
            })
            .collect();
        let input = egui::RawInput {
            screen_rect: Some(bounds),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            show(
                ui,
                7,
                &texture,
                Interaction {
                    focused: true,
                    ..Default::default()
                },
                &|action| actions.borrow_mut().push(action),
                |command| ctx.send_viewport_cmd(command),
            );
            if ui.ctx().current_pass_index() == 0 {
                ui.ctx()
                    .request_discard("batched keyboard commands must dispatch once");
            }
        });
        output.textures_delta.clear();
        assert_eq!(output.platform_output.num_completed_passes, 2);
        assert_no_geometry(&output);
        assert_eq!(image_mesh(&output, &texture), bounds);
        assert_eq!(actions.into_inner(), expected);
    }
}

#[test]
fn keyboard_zoom_and_movement_leave_text_editing_and_command_shortcuts_alone() {
    for editing in [false, true] {
        for modifiers in [
            Modifiers::NONE,
            Modifiers {
                ctrl: true,
                ..Modifiers::NONE
            },
            Modifiers {
                command: true,
                mac_cmd: true,
                ..Modifiers::NONE
            },
            Modifiers {
                alt: true,
                ..Modifiers::NONE
            },
            Modifiers {
                shift: true,
                ..Modifiers::NONE
            },
        ] {
            let ctx = egui::Context::default();
            let texture = texture(&ctx);
            let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0));
            let actions = RefCell::new(Vec::new());
            let mut name = "Reference".to_owned();
            for pressed in [false, true] {
                let input = egui::RawInput {
                    screen_rect: Some(bounds),
                    events: [egui::Key::Plus, egui::Key::ArrowLeft]
                        .into_iter()
                        .map(|key| Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: pressed,
                            modifiers,
                        })
                        .collect(),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    if editing {
                        ui.add(egui::TextEdit::singleline(&mut name))
                            .request_focus();
                    }
                    show(
                        ui,
                        7,
                        &texture,
                        Interaction {
                            focused: true,
                            ..Default::default()
                        },
                        &|action| actions.borrow_mut().push(action),
                        |command| ctx.send_viewport_cmd(command),
                    );
                });
                output.textures_delta.clear();
                assert_no_geometry(&output);
            }
            assert_eq!(
                actions.into_inner(),
                if !editing && (modifiers == Modifiers::NONE || modifiers.shift) {
                    if modifiers.shift {
                        vec![
                            Action::Zoom(7, vec![Zoom::Scale(snip2pin::pin::FAST_ZOOM_FACTOR)]),
                            Action::Move(7, [-50, 0]),
                        ]
                    } else {
                        vec![Action::Zoom(7, vec![Zoom::In]), Action::Move(7, [-1, 0])]
                    }
                } else {
                    vec![]
                }
            );
        }
    }
}

#[test]
fn tiny_image_right_click_does_not_enlarge_the_image_or_start_a_native_gesture() {
    for size in [egui::vec2(3.0, 3.0), egui::vec2(14.0, 120.0)] {
        let ctx = egui::Context::default();
        let texture = texture(&ctx);
        let bounds = Rect::from_min_size(Pos2::ZERO, size);
        for (index, events) in [
            vec![Event::PointerMoved(bounds.center())],
            vec![secondary(bounds.center(), true)],
            vec![secondary(bounds.center(), false)],
        ]
        .into_iter()
        .enumerate()
        {
            let (output, actions) =
                paint_image(&ctx, &texture, bounds, events, index as f64 * 0.1, false);
            assert_eq!(
                actions,
                if index == 2 {
                    vec![Action::MenuPin(7, bounds.center())]
                } else {
                    vec![]
                }
            );
            assert_eq!(image_mesh(&output, &texture), bounds);
            assert!(commands(&output).iter().all(|command| !matches!(
                command,
                ViewportCommand::StartDrag | ViewportCommand::BeginResize(_)
            )));
        }
    }
}

#[test]
fn locked_images_ignore_drag_resize_double_click_and_escape_but_keep_the_menu() {
    {
        for point in [egui::pos2(1.0, 1.0), egui::pos2(120.0, 80.0)] {
            let ctx = egui::Context::default();
            let texture = texture(&ctx);
            let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 160.0));
            for (index, events) in [
                vec![Event::PointerMoved(point)],
                vec![pointer(point, true)],
                vec![pointer(point, false)],
                vec![pointer(point, true)],
                vec![pointer(point, false)],
                vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                vec![secondary(point, true)],
                vec![secondary(point, false)],
            ]
            .into_iter()
            .enumerate()
            {
                let actions = RefCell::new(Vec::new());
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        events,
                        time: Some(index as f64 * 0.05),
                        ..Default::default()
                    },
                    |ui| {
                        let ctx = ui.ctx().clone();
                        show(
                            ui,
                            7,
                            &texture,
                            Interaction {
                                locked: true,
                                ..Default::default()
                            },
                            &|action| actions.borrow_mut().push(action),
                            |command| ctx.send_viewport_cmd(command),
                        );
                    },
                );
                output.textures_delta.clear();
                assert_eq!(image_mesh(&output, &texture), bounds);
                // egui synchronizes the native theme on a context's first frame.
                let expected_commands = if index == 0 {
                    vec![ViewportCommand::SetTheme(egui::SystemTheme::SystemDefault)]
                } else {
                    vec![]
                };
                assert_eq!(commands(&output), expected_commands.as_slice());
                assert_eq!(
                    output.platform_output.cursor_icon,
                    egui::CursorIcon::Default
                );
                assert_eq!(
                    actions.into_inner(),
                    if index == 7 {
                        vec![Action::MenuPin(7, point)]
                    } else if index == 1 || index == 3 {
                        vec![Action::UnlockHint(7)]
                    } else {
                        vec![]
                    }
                );
            }
            let actions = RefCell::new(Vec::new());
            let mut input = egui::RawInput {
                screen_rect: Some(bounds),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .events = vec![egui::ViewportEvent::Close];
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                show(
                    ui,
                    7,
                    &texture,
                    Interaction {
                        locked: true,
                        ..Default::default()
                    },
                    &|action| actions.borrow_mut().push(action),
                    |command| ctx.send_viewport_cmd(command),
                );
            });
            output.textures_delta.clear();
            assert_eq!(commands(&output), &[ViewportCommand::CancelClose]);
            assert!(actions.into_inner().is_empty());
        }
    }
}
