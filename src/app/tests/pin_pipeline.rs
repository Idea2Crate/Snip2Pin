use super::*;

#[cfg(target_os = "linux")]
#[test]
fn a_pasted_pin_requests_focus_once_after_mapping() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let image = ColorImage::filled([120, 60], egui::Color32::BLUE);
    app.sender
        .send(super::clipboard::paste_event(Some(Arc::new(image))))
        .unwrap();
    consume(&mut app, &ctx, Default::default());

    // The Linux focus path emits an egui command without touching a real window.
    app.test_fixtures = false;
    let rect = app.session.pins[&1].window.initial;
    let mut frame = |occluded| {
        let mut raw = input(1, rect, 1.5, vec![]);
        raw.viewports.get_mut(&pin_id(1)).unwrap().occluded = occluded;
        paint_pin(&app, &ctx, raw);
        let root = consume(&mut app, &ctx, Default::default());
        root.viewport_output[&pin_id(1)]
            .commands
            .contains(&ViewportCommand::Focus)
    };
    if !platform::x11::wayland_session() || platform::uses_xwayland() {
        assert!(!frame(None), "drawing does not imply X11 visibility");
    }
    assert!(frame(Some(false)));
    assert!(!frame(Some(false)), "later frames must not steal focus");
}

#[test]
fn retained_pin_callback_reads_lock_changes_before_body_input() {
    for locked in [true, false] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        app.set_pin_locked(1, !locked, &ctx);
        let callback = pin_callback(&app, &ctx, pin_id(1));
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(63.0, 42.0));
        let point = rect.size().to_pos2() / 2.0;
        let mut warm = ctx.run_ui(
            input(1, rect, 1.0, vec![egui::Event::PointerMoved(point)]),
            |ui| callback(ui),
        );
        warm.textures_delta.clear();
        // The root need not publish a replacement callback before child input.
        app.set_pin_locked(1, locked, &ctx);
        let mut child = ctx.run_ui(
            input(
                1,
                rect,
                1.0,
                vec![egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
            ),
            |ui| callback(ui),
        );
        child.textures_delta.clear();
        let events = app.events.try_iter().collect::<Vec<_>>();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, Event::Pin(PinAction::UnlockHint(1), _)))
                .count(),
            usize::from(locked),
            "retained callback must read the current lock state"
        );
        if locked {
            assert!(
                geometry(&child, 1).is_empty(),
                "a newly locked body must not start a native gesture"
            );
        } else {
            assert!(
                geometry(&child, 1).iter().any(|command| matches!(
                    command,
                    ViewportCommand::StartDrag | ViewportCommand::BeginResize(_)
                )),
                "a newly unlocked body must allow native gestures"
            );
        }
        for event in events {
            app.handle_event(event, &ctx);
        }
        assert_eq!(app.layer_presentation.is_some(), locked);
    }
}

#[test]
fn text_hint_escapes_a_small_pin_and_stays_on_the_pointed_display() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    ctx.global_style_mut(|style| {
        style.interaction.tooltip_delay = 0.0;
        style.interaction.show_tooltips_only_when_still = false;
    });
    let mut app = tiny_pin_app(&ctx);
    let area = egui::Rect::from_min_max(egui::pos2(-700.0, 30.0), egui::pos2(-20.0, 450.0));
    let pin = app.session.pins.get_mut(&1).unwrap();
    let scale = 2.0;
    let units = DESKTOP_UNITS.per_point(scale);
    platform::viewport_tooltip::configure_x11(&ctx, || Arc::from([area * units]));
    pin.content
        .bitmap()
        .finish_recognition(Some(pin::ImageText(vec![pin::TextLine {
            text: "sample".into(),
            bounds: egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            spans: vec![],
        }])));
    let rect = egui::Rect::from_min_max(area.max - egui::vec2(26.0, 26.0), area.max);
    let point = egui::pos2(13.0, 13.0);
    let frame = |events| paint_pin(&app, &ctx, input(1, rect, scale, events));
    frame(vec![egui::Event::PointerMoved(point)]);
    let output = frame(vec![]);
    let (id, hint) = output
        .viewport_output
        .iter()
        .find(|(_, viewport)| viewport.parent == pin_id(1))
        .expect("a separate tooltip viewport");
    let size = hint.builder.inner_size.unwrap();
    let bounds = egui::Rect::from_min_size(hint.builder.position.unwrap(), size);
    assert!(size.x > rect.width() && area.contains_rect(bounds));
    assert!(bounds.bottom() < rect.center().y);
    assert_eq!(hint.builder.active, Some(false));
    assert_eq!(hint.builder.mouse_passthrough, Some(true));
    assert!(geometry(&output, 1).is_empty());

    // Another window can cover a stationary pointer without a PointerGone.
    let mut covered = input(1, rect, scale, vec![egui::Event::WindowFocused(false)]);
    covered.focused = false;
    let source = covered.viewports.get_mut(&pin_id(1)).unwrap();
    source.focused = Some(false);
    source.occluded = Some(true);
    assert!(
        !paint_pin(&app, &ctx, covered.clone())
            .viewport_output
            .contains_key(id),
        "a covered pin must retire its floating tooltip"
    );
    covered.events = vec![egui::Event::PointerMoved(point)];
    assert!(
        !paint_pin(&app, &ctx, covered.clone())
            .viewport_output
            .contains_key(id),
        "stale movement over a hidden pin must not recreate the tooltip"
    );
    covered.viewports.get_mut(&pin_id(1)).unwrap().occluded = Some(false);
    assert!(
        paint_pin(&app, &ctx, covered)
            .viewport_output
            .contains_key(id),
        "a visible pin can be hovered without keyboard focus"
    );
    let gone = frame(vec![egui::Event::PointerGone]);
    assert!(!gone.viewport_output.contains_key(id));

    // The window manager can consume the button release during a native drag.
    frame(vec![egui::Event::PointerMoved(point)]);
    let drag = frame(vec![egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert_eq!(geometry(&drag, 1), [&ViewportCommand::StartDrag]);
    assert!(!drag.viewport_output.contains_key(id));
    frame(vec![egui::Event::PointerGone]);
    let moved = rect.translate(egui::vec2(-90.0, -40.0));
    let returned = input(1, moved, scale, vec![egui::Event::PointerMoved(point)]);
    assert!(
        paint_pin(&app, &ctx, returned)
            .viewport_output
            .contains_key(id),
        "text hints must resume after a native drag without another click"
    );

    // The menu can take the leave event when another application gets focus.
    app.open_pin_menu(1, None, &ctx);
    app.close_pin_menu(&ctx);
    let after_menu = |events| paint_pin(&app, &ctx, input(1, moved, scale, events));
    assert!(!after_menu(vec![]).viewport_output.contains_key(id));
    let hover = egui::Event::PointerMoved(point + egui::vec2(1.0, 0.0));
    assert!(after_menu(vec![hover]).viewport_output.contains_key(id));
}

#[test]
fn small_locked_image_press_reaches_the_screen_notice_presentation() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    let rect = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(26.0, 26.0));
    let point = egui::pos2(13.0, 13.0);
    paint_pin(
        &app,
        &ctx,
        input(1, rect, 1.0, vec![egui::Event::PointerMoved(point)]),
    );
    paint_pin(
        &app,
        &ctx,
        input(
            1,
            rect,
            1.0,
            vec![egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
    );
    consume(&mut app, &ctx, input(1, rect, 1.0, vec![]));
    assert!(app.layer_presentation.is_some());
    assert!(app.session.pins[&1].locked());
    assert!(matches!(app.phase, Phase::Idle));
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    setup.textures_delta.clear();
    let callback = setup.viewport_output[&layer_id(0)]
        .viewport_ui_cb
        .as_ref()
        .unwrap();
    let mut layer_input = egui::RawInput {
        viewport_id: layer_id(0),
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            app.layers[&0].display.logical_size().into(),
        )),
        ..Default::default()
    };
    layer_input
        .viewports
        .insert(layer_id(0), egui::ViewportInfo::default());
    let mut output = ctx.run_ui(layer_input, |ui| callback(ui));
    output.textures_delta.clear();
    let text = ui::screen_hint::unlock_text(&ctx);
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text_shape) if text_shape.galley.text() == text)));
    assert!(
        output
            .viewport_output
            .values()
            .flat_map(|viewport| &viewport.commands)
            .all(|command| !matches!(
                command,
                ViewportCommand::Focus | ViewportCommand::MousePassthrough(false)
            ))
    );
}

fn key_tap(key: egui::Key) -> [egui::Event; 2] {
    [true, false].map(|pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    })
}

fn input(id: u64, rect: egui::Rect, scale: f32, events: Vec<egui::Event>) -> egui::RawInput {
    let mut input = egui::RawInput {
        viewport_id: pin_id(id),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, rect.size())),
        events,
        ..Default::default()
    };
    input.viewports.insert(
        pin_id(id),
        egui::ViewportInfo {
            inner_rect: Some(rect),
            outer_rect: Some(rect),
            native_pixels_per_point: Some(scale),
            focused: Some(true),
            ..Default::default()
        },
    );
    input
}

fn pin_callback(
    app: &Snip2Pin,
    ctx: &egui::Context,
    viewport: ViewportId,
) -> Arc<egui::DeferredViewportUiCallback> {
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    setup.textures_delta.clear();
    setup.viewport_output[&viewport]
        .viewport_ui_cb
        .clone()
        .expect("production pin callback")
}

fn paint_pin(app: &Snip2Pin, ctx: &egui::Context, input: egui::RawInput) -> egui::FullOutput {
    let callback = pin_callback(app, ctx, input.viewport_id);
    let mut output = ctx.run_ui(input, |ui| {
        callback(ui);
        if ui.ctx().current_pass_index() == 0 {
            ui.ctx()
                .request_discard("pin input must dispatch once across passes");
        }
    });
    output.textures_delta.clear();
    output
}

fn consume(app: &mut Snip2Pin, ctx: &egui::Context, mut input: egui::RawInput) -> egui::FullOutput {
    input.viewport_id = ViewportId::ROOT;
    input.screen_rect = None;
    input.events.clear();
    let mut output = ctx.run_ui(input, |ui| {
        eframe::App::logic(app, ui.ctx(), &mut eframe::Frame::_new_kittest());
    });
    output.textures_delta.clear();
    output
}

fn geometry(output: &egui::FullOutput, id: u64) -> Vec<&ViewportCommand> {
    output
        .viewport_output
        .get(&pin_id(id))
        .into_iter()
        .flat_map(|viewport| &viewport.commands)
        .filter(|command| {
            matches!(
                command,
                ViewportCommand::InnerSize(_)
                    | ViewportCommand::OuterPosition(_)
                    | ViewportCommand::StartDrag
                    | ViewportCommand::BeginResize(_)
            )
        })
        .collect()
}

#[test]
fn callback_keys_keep_child_observations_when_root_geometry_is_stale() {
    for (scale, zoom) in [(1.0, 1.0), (2.0, 1.25), (1.5, 2.0)] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.set_zoom_factor(zoom);
        let mut app = tiny_pin_app(&ctx);
        let original = app.session.pins[&1].content.bitmap().pixels.clone();
        let initial = app.session.pins[&1].window.initial;
        let rect = egui::Rect::from_min_size(egui::pos2(-80.0, 45.0), egui::vec2(240.0, 160.0));
        let child = paint_pin(
            &app,
            &ctx,
            input(
                1,
                rect,
                scale,
                key_tap(egui::Key::ArrowRight)
                    .into_iter()
                    .chain(key_tap(egui::Key::Equals))
                    .collect(),
            ),
        );
        assert!(geometry(&child, 1).is_empty());
        let stale = egui::Rect::from_min_size(egui::pos2(500.0, 600.0), egui::vec2(900.0, 700.0));
        let root = consume(&mut app, &ctx, input(1, stale, 4.0, vec![]));
        let commands = geometry(&root, 1);
        assert_eq!(commands.len(), 2, "one move and one resize: {commands:?}");
        let step = if cfg!(target_os = "macos") {
            1.0
        } else {
            scale.recip()
        };
        assert!(commands.iter().any(|command| {
            matches!(command, ViewportCommand::OuterPosition(position)
                if (*position - (rect.min + egui::vec2(step / zoom, 0.0))).length() < 0.001)
        }));
        assert!(commands.iter().any(|command| {
            matches!(command, ViewportCommand::InnerSize(size)
                if (*size - rect.size() * 1.01).length() < 0.001)
        }));
        assert!(Arc::ptr_eq(
            &original,
            &app.session.pins[&1].content.bitmap().pixels
        ));
        assert_eq!(app.session.pins[&1].window.initial, initial);

        paint_pin(
            &app,
            &ctx,
            input(1, rect, scale, key_tap(egui::Key::Num0).into()),
        );
        let restored = consume(&mut app, &ctx, input(1, stale, 4.0, vec![]));
        let expected = egui::vec2(original.width() as f32, original.height() as f32) / scale / zoom;
        assert!(matches!(geometry(&restored, 1).as_slice(),
            [ViewportCommand::InnerSize(size)] if (*size - expected).length() < 0.001));
    }
}

#[test]
fn recording_prevents_pin_callback_keys_from_dispatching_window_commands() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.session.launcher.recording.start();
    let rect = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(240.0, 160.0));
    let child = paint_pin(
        &app,
        &ctx,
        input(
            1,
            rect,
            2.0,
            key_tap(egui::Key::ArrowRight)
                .into_iter()
                .chain([default_capture_key()])
                .chain(key_tap(egui::Key::Equals))
                .chain(key_tap(egui::Key::Escape))
                .collect(),
        ),
    );
    assert!(geometry(&child, 1).is_empty());
    let root = consume(&mut app, &ctx, input(1, rect, 2.0, vec![]));
    assert!(geometry(&root, 1).is_empty());
    assert!(
        app.session.pins.contains_key(&1),
        "recording Escape cannot close a pin"
    );
    assert!(matches!(app.phase, Phase::Idle));
}

#[test]
fn unfocused_popup_escape_delivered_to_the_pin_closes_only_the_menu() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let rect = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(240.0, 160.0));
    let callback = pin_callback(&app, &ctx, pin_id(1));
    let point = egui::pos2(100.0, 100.0);
    for events in [
        vec![egui::Event::PointerMoved(point)],
        vec![egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        vec![egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        let mut output = ctx.run_ui(input(1, rect, 1.0, events), |ui| callback(ui));
        output.textures_delta.clear();
        consume(&mut app, &ctx, input(1, rect, 1.0, vec![]));
    }
    assert!(
        app.pin_menu.is_some(),
        "the actual right click opens a menu"
    );
    let mut keys = input(1, rect, 1.0, key_tap(egui::Key::Escape).into());
    keys.viewports.insert(
        pin_menu_id(),
        egui::ViewportInfo {
            focused: Some(false),
            ..Default::default()
        },
    );
    let mut output = ctx.run_ui(keys, |ui| {
        callback(ui);
        if ui.ctx().current_pass_index() == 0 {
            ui.ctx().request_discard("menu dismissal owns every pass");
        }
    });
    output.textures_delta.clear();
    let root = consume(&mut app, &ctx, input(1, rect, 1.0, vec![]));
    assert!(
        app.session.pins.contains_key(&1),
        "menu Escape must not close its pin"
    );
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    assert!(app.pin_menu.is_none());
    assert!(geometry(&root, 1).is_empty());
    let mut output = ctx.run_ui(input(1, rect, 1.0, vec![]), |ui| callback(ui));
    output.textures_delta.clear();
    assert!(
        app.events.try_recv().is_err(),
        "an existing callback must not replay the dismissed input"
    );
    consume(&mut app, &ctx, input(1, rect, 1.0, vec![]));
    paint_pin(
        &app,
        &ctx,
        input(1, rect, 1.0, key_tap(egui::Key::ArrowRight).into()),
    );
    let root = consume(&mut app, &ctx, input(1, rect, 1.0, vec![]));
    assert!(
        !geometry(&root, 1).is_empty(),
        "fresh input works after dismissal"
    );
}

#[test]
fn popup_owns_keys_scroll_and_the_outside_click_on_another_pin() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    add_second_test_pin(&mut app);
    let rect = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(240.0, 160.0));
    app.open_pin_menu(1, None, &ctx);
    for target in [1, 2] {
        let mut events: Vec<_> = key_tap(egui::Key::ArrowRight)
            .into_iter()
            .chain([default_capture_key()])
            .chain(key_tap(egui::Key::Equals))
            .chain(key_tap(egui::Key::Num0))
            .collect();
        events.extend([
            egui::Event::PointerMoved(egui::pos2(100.0, 100.0)),
            egui::Event::MouseWheel {
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, 1.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Start,
            },
            egui::Event::Zoom(1.25),
        ]);
        let child = paint_pin(&app, &ctx, input(target, rect, 2.0, events));
        let root = consume(&mut app, &ctx, input(target, rect, 2.0, vec![]));
        for id in [1, 2] {
            assert!(geometry(&child, id).is_empty());
            assert!(geometry(&root, id).is_empty());
        }
        assert_eq!(app.session.pins.len(), 2);
        assert!(app.pin_menu.is_some());
    }
    let copy = rect.size().to_pos2() / 2.0;
    for events in [
        vec![egui::Event::PointerMoved(copy)],
        vec![egui::Event::PointerButton {
            pos: copy,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        vec![egui::Event::PointerButton {
            pos: copy,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        let child = paint_pin(&app, &ctx, input(2, rect, 1.0, events));
        let root = consume(&mut app, &ctx, input(2, rect, 1.0, vec![]));
        assert!(geometry(&child, 2).is_empty());
        assert!(geometry(&root, 2).is_empty());
        assert!(
            root.platform_output.commands.is_empty(),
            "dismissal must not copy"
        );
    }
    assert!(app.pin_menu.is_none());
    assert_eq!(app.session.pins.len(), 2);
}

#[test]
fn pin_blur_before_the_menu_focus_callback_does_not_dismiss_the_menu() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.open_pin_menu(1, None, &ctx);
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.show_pins(ui.ctx());
        app.show_pin_menu(ui.ctx());
    });
    setup.textures_delta.clear();
    let pin = setup.viewport_output[&pin_id(1)]
        .viewport_ui_cb
        .as_ref()
        .expect("pin callback");
    let menu = setup.viewport_output[&pin_menu_id()]
        .viewport_ui_cb
        .as_ref()
        .expect("menu callback");
    let rect = app.session.pins[&1].window.initial;
    let mut blur = input(1, rect, 1.0, vec![egui::Event::WindowFocused(false)]);
    blur.focused = false;
    blur.viewports.get_mut(&pin_id(1)).expect("pin").focused = Some(false);
    blur.viewports.insert(
        pin_menu_id(),
        egui::ViewportInfo {
            focused: Some(false),
            ..Default::default()
        },
    );
    let mut output = ctx.run_ui(blur, |ui| pin(ui));
    output.textures_delta.clear();
    consume(&mut app, &ctx, input(1, rect, 1.0, vec![]));
    assert!(
        app.pin_menu.is_some(),
        "a stale menu focus cache must not dismiss a menu during focus transfer"
    );
    let mut gained = egui::RawInput {
        viewport_id: pin_menu_id(),
        events: vec![egui::Event::WindowFocused(true)],
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            ui::pin::MENU_SIZE,
        )),
        ..Default::default()
    };
    gained.viewports.insert(
        pin_menu_id(),
        egui::ViewportInfo {
            focused: Some(true),
            ..Default::default()
        },
    );
    let mut output = ctx.run_ui(gained, |ui| menu(ui));
    output.textures_delta.clear();
    consume(&mut app, &ctx, input(1, rect, 1.0, vec![]));
    assert!(app.pin_menu.is_some() && app.session.pins.contains_key(&1));
}

#[test]
fn focus_loss_dismisses_a_popup_only_with_authoritative_external_focus() {
    for current_focus in [Some(true), Some(false), None] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        app.open_pin_menu(1, None, &ctx);
        let rect = app.session.pins[&1].window.initial;
        let mut blur = input(1, rect, 1.0, vec![egui::Event::WindowFocused(false)]);
        blur.focused = false;
        blur.viewports.get_mut(&pin_id(1)).expect("pin").focused = Some(false);
        blur.viewports.insert(
            pin_menu_id(),
            egui::ViewportInfo {
                focused: Some(false),
                ..Default::default()
            },
        );
        paint_pin(&app, &ctx, blur);
        let events: Vec<_> = app.events.try_iter().collect();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(
                    event,
                    Event::PinMenu {
                        action: PinMenuEvent::FocusLost,
                        ..
                    }
                ))
                .count(),
            1,
            "a blur requests one authoritative focus check"
        );
        assert!(!events.iter().any(|event| matches!(
            event,
            Event::PinMenu {
                action: PinMenuEvent::Close(_),
                ..
            }
        )));
        let mut checks = 0;
        let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            app.check_pin_menu_focus(ctx, |_| {
                checks += 1;
                current_focus
            });
        });
        assert_eq!(checks, 1);
        assert_eq!(app.pin_menu.is_some(), current_focus != Some(false));
        assert!(app.session.pins.contains_key(&1));
    }
}

#[test]
fn focused_pin_can_start_local_capture_while_home_is_hidden() {
    for focused in [false, true] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        app.home_visible = false;
        let rect = app.session.pins[&1].window.initial;
        let mut keys = input(1, rect, 1.0, vec![default_capture_key()]);
        keys.viewports.get_mut(&pin_id(1)).unwrap().focused = Some(focused);
        paint_pin(&app, &ctx, keys);
        consume(&mut app, &ctx, Default::default());
        assert_eq!(app.phase.active(), focused);
        assert!(app.session.pins.contains_key(&1));
    }
}

#[test]
fn escape_on_the_focused_pin_cancels_recapture_without_closing_it() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let callback = pin_callback(&app, &ctx, pin_id(1));
    let rect = app.session.pins[&1].window.initial;
    let escape = |app: &mut Snip2Pin| {
        let keys = input(1, rect, 1.0, key_tap(egui::Key::Escape).into());
        let mut output = ctx.run_ui(keys, |ui| callback(ui));
        output.textures_delta.clear();
        consume(app, &ctx, Default::default());
    };

    for (locked, ready) in [(false, false), (false, true), (true, false), (true, true)] {
        if app.session.pins[&1].locked() != locked {
            app.toggle_pin_lock(1, &ctx);
        }
        let request = app.start_capture_request();
        if ready {
            app.accept_capture(request, Ok(vec![fixtures::snapshot()]), None, &ctx);
        }
        escape(&mut app);
        assert!(app.session.pins.contains_key(&1));
        assert!(matches!(app.phase, Phase::Idle));
    }
    escape(&mut app);
    assert!(app.session.pins[&1].locked());
    app.toggle_pin_lock(1, &ctx);
    escape(&mut app);
    assert!(app.session.pins.is_empty());
}

#[test]
fn a_pin_frame_during_recapture_cannot_open_a_placeholder_overlay() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let callback = pin_callback(&app, &ctx, pin_id(1));
    let request = app.start_capture_request();
    app.accept_capture(request, Ok(vec![fixtures::snapshot()]), None, &ctx);
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(197.0, 36.0));
    let mut pin = ctx.run_ui(input(1, rect, 1.0, vec![]), |ui| callback(ui));
    pin.textures_delta.clear();
    assert!(!pin.viewport_output.contains_key(&layer_id(0)));
}

#[test]
fn menu_dismissal_releases_pin_input_while_home_only_runs_logic() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.home_visible = false;
    let rect = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(240.0, 160.0));
    let callback = pin_callback(&app, &ctx, pin_id(1));
    let escape = || {
        let mut output = ctx.run_ui(
            input(1, rect, 1.0, key_tap(egui::Key::Escape).into()),
            |ui| callback(ui),
        );
        output.textures_delta.clear();
        output.viewport_output
    };
    let handle_events = |app: &mut Snip2Pin| {
        ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(app, ctx, &mut eframe::Frame::_new_kittest());
        })
    };
    app.open_pin_menu(1, None, &ctx);
    assert!(
        !escape().contains_key(&pin_menu_id()),
        "a pin frame before menu registration must not create a placeholder window"
    );
    app.open_pin_menu(1, None, &ctx);
    let _ = handle_events(&mut app);
    assert!(
        app.pin_menu.is_some(),
        "an Escape queued by the previous menu must not dismiss its replacement"
    );
    escape();
    let root_frame = ctx.cumulative_frame_nr_for(ViewportId::ROOT);
    let _ = handle_events(&mut app);
    assert!(app.pin_menu.is_none() && app.session.pins.contains_key(&1));
    let mut output = ctx.run_ui(
        input(1, rect, 1.0, key_tap(egui::Key::ArrowRight).into()),
        |ui| callback(ui),
    );
    output.textures_delta.clear();
    let root = handle_events(&mut app);
    assert_eq!(ctx.cumulative_frame_nr_for(ViewportId::ROOT), root_frame);
    assert!(
        root.viewport_commands
            .get(&pin_id(1))
            .is_some_and(|commands| {
                commands
                    .iter()
                    .any(|command| matches!(command, ViewportCommand::OuterPosition(_)))
            }),
        "a hidden Home must not retain menu ownership over fresh pin input"
    );
}

#[test]
fn old_pin_callbacks_observe_recording_start_completion_and_cancel() {
    for cancel in [false, true] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        app.session.launcher.preferences.language = Language::English;
        let previous = app.session.launcher.preferences.binding;
        let _ = home_frame(&mut app, &ctx, vec![]);
        let setup = home_frame(&mut app, &ctx, vec![]);
        let callback = setup.viewport_output[&pin_id(1)]
            .viewport_ui_cb
            .as_ref()
            .expect("callback created before recording")
            .clone();
        let change = setup
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == Locale::English.text(Text::ChangeShortcut) =>
                {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("change shortcut control");
        let _ = home_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(change)]);
        for pressed in [true, false] {
            let _ = home_frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerButton {
                    pos: change,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert!(
            app.session.launcher.recording.active(),
            "the real home action starts recording"
        );
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(240.0, 160.0));
        let paint_old = |keys: Vec<egui::Event>| {
            let mut output = ctx.run_ui(input(1, rect, 2.0, keys), |ui| callback(ui));
            output.textures_delta.clear();
            output
        };
        let keys = || {
            key_tap(egui::Key::ArrowRight)
                .into_iter()
                .chain(key_tap(egui::Key::Equals))
                .chain(key_tap(egui::Key::Escape))
                .collect()
        };
        let output = paint_old(keys());
        assert!(geometry(&output, 1).is_empty());
        let output = consume(&mut app, &ctx, input(1, rect, 2.0, vec![]));
        assert!(geometry(&output, 1).is_empty());
        assert!(app.session.pins.contains_key(&1));
        let finish = if cancel {
            key_tap(egui::Key::Escape).into()
        } else {
            [true, false]
                .map(|pressed| egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: Some(egui::Key::Q),
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                })
                .into()
        };
        let _ = home_frame(&mut app, &ctx, finish);
        assert!(!app.session.launcher.recording.active());
        assert_eq!(app.session.launcher.preferences.binding == previous, cancel);
        let output = paint_old(keys());
        assert!(
            geometry(&output, 1).is_empty(),
            "completion/cancel still owns this root frame"
        );
        assert!(
            app.events.try_recv().is_err(),
            "old callbacks cannot enqueue pin commands"
        );
        let _ = home_frame(&mut app, &ctx, vec![]);
        let _ = paint_old(
            key_tap(egui::Key::ArrowRight)
                .into_iter()
                .chain(key_tap(egui::Key::Equals))
                .collect(),
        );
        let output = consume(&mut app, &ctx, input(1, rect, 2.0, vec![]));
        assert!(
            !geometry(&output, 1).is_empty(),
            "pin keyboard input resumes on the next root frame"
        );
    }
}

#[test]
fn hiding_home_dismisses_recording_and_releases_existing_pin_callbacks() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let previous = app.session.launcher.preferences.binding;
    app.session.launcher.recording.start();
    let callback = pin_callback(&app, &ctx, pin_id(1));
    assert!(ui::shortcut::Recorder::input_blocked(&ctx));
    let hidden = ctx.run_logic(&egui::RawInput::default(), |ctx| app.hide_home(ctx));
    assert!(!app.home_visible && !app.exiting);
    assert!(!app.session.launcher.recording.active());
    assert!(!ui::shortcut::Recorder::input_blocked(&ctx));
    assert_eq!(app.session.launcher.preferences.binding, previous);
    assert!(app.menu_state().capture_enabled);
    assert!(hidden.viewport_commands[&ViewportId::ROOT].contains(&ViewportCommand::Visible(false)));
    let rect = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(240.0, 160.0));
    let mut output = ctx.run_ui(
        input(1, rect, 2.0, key_tap(egui::Key::ArrowRight).into()),
        |ui| callback(ui),
    );
    output.textures_delta.clear();
    let output = consume(&mut app, &ctx, input(1, rect, 2.0, vec![]));
    assert!(
        !geometry(&output, 1).is_empty(),
        "pins work without reopening hidden home"
    );
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| app.capture_command(ctx));
    assert!(
        matches!(app.phase, Phase::Reading(_)),
        "generated demo capture works after hiding home"
    );
}

#[test]
fn queued_callback_keys_cannot_move_or_resize_a_pin_locked_before_consumption() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let rect = egui::Rect::from_min_size(egui::pos2(50.0, 60.0), egui::vec2(240.0, 160.0));
    paint_pin(
        &app,
        &ctx,
        input(
            1,
            rect,
            2.0,
            key_tap(egui::Key::ArrowRight)
                .into_iter()
                .chain(key_tap(egui::Key::Equals))
                .collect(),
        ),
    );
    app.toggle_pin_lock(1, &ctx);
    let root = consume(&mut app, &ctx, input(1, rect, 2.0, vec![]));
    assert!(app.session.pins[&1].locked());
    assert!(geometry(&root, 1).is_empty());

    let pointer = egui::pos2(100.0, 100.0);
    let child = paint_pin(
        &app,
        &ctx,
        input(
            1,
            rect,
            2.0,
            vec![
                egui::Event::PointerMoved(pointer),
                egui::Event::PointerButton {
                    pos: pointer,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ),
    );
    assert!(geometry(&child, 1).is_empty());
    let root = consume(&mut app, &ctx, input(1, rect, 2.0, vec![]));
    assert!(geometry(&root, 1).is_empty());
}

#[test]
fn callback_wheel_continuation_on_another_pin_resizes_only_the_original_target() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    add_second_test_pin(&mut app);
    let first = egui::Rect::from_min_size(egui::pos2(50.0, 60.0), egui::vec2(240.0, 160.0));
    let second = egui::Rect::from_min_size(egui::pos2(500.0, 60.0), egui::vec2(360.0, 200.0));
    let wheel = |phase, delta| egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, delta),
        modifiers: egui::Modifiers::NONE,
        phase,
    };
    paint_pin(
        &app,
        &ctx,
        input(
            1,
            first,
            2.0,
            vec![
                egui::Event::PointerMoved(egui::pos2(100.0, 100.0)),
                wheel(egui::TouchPhase::Start, 0.0),
            ],
        ),
    );
    let mut continued = input(
        2,
        second,
        1.0,
        vec![
            egui::Event::PointerMoved(egui::pos2(100.0, 100.0)),
            wheel(egui::TouchPhase::Move, 1.0),
        ],
    );
    continued.viewports.insert(
        pin_id(1),
        input(1, first, 2.0, vec![]).viewports[&pin_id(1)].clone(),
    );
    let child = paint_pin(&app, &ctx, continued.clone());
    assert!(geometry(&child, 1).is_empty());
    assert!(geometry(&child, 2).is_empty());
    let root = consume(&mut app, &ctx, continued);
    let commands = geometry(&root, 1);
    assert_eq!(commands.len(), 2, "one anchored resize: {commands:?}");
    assert!(commands.iter().any(|command| {
        matches!(command, ViewportCommand::InnerSize(size)
            if size.x > first.width() && size.y > first.height())
    }));
    assert!(geometry(&root, 2).is_empty());
}
