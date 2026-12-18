use super::*;
use snip2pin::editor::View;

#[test]
fn fullscreen_editor_viewports_use_the_observed_image_screen_at_each_ui_scale() {
    for zoom in [1.0, 1.25, 2.0] {
        for current in [
            egui::Rect::from_min_size(egui::pos2(-1440.0, 24.0), egui::vec2(1440.0, 876.0)),
            egui::Rect::from_min_size(egui::pos2(1280.0, 24.0), egui::vec2(1440.0, 876.0)),
            egui::Rect::from_min_size(egui::pos2(0.0, -900.0), egui::vec2(1440.0, 876.0)),
        ] {
            let ctx = egui::Context::default();
            ctx.set_embed_viewports(false);
            ctx.set_zoom_factor(zoom);
            let mut warm = ctx.run_ui(Default::default(), |_| {});
            warm.textures_delta.clear();
            let mut app = tiny_pin_app(&ctx);
            let other = egui::Rect::from_min_size(egui::pos2(0.0, 24.0), egui::vec2(1280.0, 876.0));
            app.session.pins.get_mut(&1).unwrap().window.work_areas = Arc::from([other, current]);
            let mut input = egui::RawInput::default();
            input.viewports.insert(
                pin_id(1),
                egui::ViewportInfo {
                    inner_rect: Some(current / zoom),
                    native_pixels_per_point: Some(1.0),
                    ..Default::default()
                },
            );
            let mut output = ctx.run_ui(input, |ui| {
                app.begin_editor(1, ui.ctx());
                ui::editor::get(ui.ctx(), 1)
                    .unwrap()
                    .lock()
                    .unwrap()
                    .style_open = true;
                app.show_editor(ui.ctx());
            });
            output.textures_delta.clear();
            let host = app.session.editor().unwrap();
            let palette = &output.viewport_output[&host.viewport()].builder;
            let toolbar = egui::Rect::from_min_size(
                palette.position.unwrap() * zoom,
                palette.inner_size.unwrap() * zoom,
            );
            assert!(current.contains_rect(toolbar), "{zoom}: {toolbar:?}");
            let style = &output.viewport_output[&host.styles_viewport()].builder;
            let popup = egui::Rect::from_min_size(
                style.position.unwrap() * zoom,
                style.inner_size.unwrap() * zoom,
            );
            assert!(current.contains_rect(popup));
            assert!(!popup.intersect(toolbar).is_positive());
            assert!(!output.viewport_output.get(&pin_id(1)).is_some_and(|pin| {
                pin.commands.iter().any(|command| {
                    matches!(
                        command,
                        ViewportCommand::OuterPosition(_) | ViewportCommand::InnerSize(_)
                    )
                })
            }));
        }
    }
}

#[test]
fn crop_undo_and_redo_restore_geometry_on_cancel_and_lock() {
    for (zoom, positioned, lock) in [
        (1.0, true, false),
        (1.25, true, false),
        (2.0, true, false),
        (1.25, false, false),
        (1.25, true, true),
    ] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.set_zoom_factor(zoom);
        let mut warm = ctx.run_ui(Default::default(), |_| {});
        warm.textures_delta.clear();
        let mut app = tiny_pin_app(&ctx);
        let original =
            egui::Rect::from_min_size(egui::pos2(-300.0, 120.0), egui::vec2(90.0, 150.0));
        let crop = egui::Rect::from_min_max(egui::pos2(1.0, 1.0), egui::pos2(3.0, 4.0));
        let cropped = View {
            image: original,
            pixels: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(3.0, 5.0)),
            orientation: Default::default(),
        }
        .rect(crop);
        let input = |bounds: egui::Rect| {
            let mut raw = egui::RawInput::default();
            raw.viewports.insert(
                pin_id(1),
                egui::ViewportInfo {
                    inner_rect: Some(bounds / zoom),
                    native_pixels_per_point: Some(1.0),
                    focused: Some(true),
                    ..Default::default()
                },
            );
            raw
        };
        let mut setup = ctx.run_ui(input(original), |ui| {
            app.begin_editor(1, ui.ctx());
            ui::editor::get(ui.ctx(), 1)
                .unwrap()
                .lock()
                .unwrap()
                .document
                .crop(crop);
            app.end_editor(EditExit::Apply, ui.ctx());
        });
        setup.textures_delta.clear();
        let mut setup = ctx.run_ui(input(cropped), |ui| {
            app.begin_editor(1, ui.ctx());
            app.show_pins(ui.ctx());
        });
        setup.textures_delta.clear();
        let callback = setup.viewport_output[&pin_id(1)]
            .viewport_ui_cb
            .as_ref()
            .unwrap();
        for (before, after, redo) in [
            (cropped, original, false),
            (original, cropped, true),
            (cropped, original, false),
        ] {
            let mut root_input = input(before);
            if !positioned {
                root_input.viewports.get_mut(&pin_id(1)).unwrap().inner_rect = None;
            }
            let mut child = root_input.clone();
            child.viewport_id = pin_id(1);
            child.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                before.size() / zoom,
            ));
            child.events = vec![egui::Event::Key {
                key: egui::Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND
                    | if redo {
                        egui::Modifiers::SHIFT
                    } else {
                        egui::Modifiers::NONE
                    },
            }];
            let mut child = ctx.run_ui(child, |ui| callback(ui));
            child.textures_delta.clear();
            let mut root = ctx.run_ui(root_input, |ui| {
                while let Ok(event) = app.events.try_recv() {
                    app.handle_event(event, ui.ctx());
                }
                app.show_pins(ui.ctx());
            });
            root.textures_delta.clear();
            let commands = &root.viewport_output[&pin_id(1)].commands;
            assert!(
                commands.contains(&ViewportCommand::InnerSize(after.size() / zoom)),
                "{zoom}: {commands:?}"
            );
            let position = commands
                .iter()
                .find(|command| matches!(command, ViewportCommand::OuterPosition(_)));
            assert_eq!(
                position,
                positioned
                    .then_some(ViewportCommand::OuterPosition(after.min / zoom))
                    .as_ref()
            );
            assert!(app.session.editor().is_some());
        }
        let mut cancelled = ctx.run_ui(input(original), |ui| {
            if lock {
                app.set_pin_locked(1, true, ui.ctx());
            } else {
                app.end_editor(EditExit::Cancel, ui.ctx());
            }
            app.show_pins(ui.ctx());
        });
        cancelled.textures_delta.clear();
        let commands = &cancelled.viewport_output[&pin_id(1)].commands;
        assert!(
            commands.contains(&ViewportCommand::InnerSize(cropped.size() / zoom)),
            "lock={lock}, zoom={zoom}, commands={commands:?}"
        );
        assert!(commands.contains(&ViewportCommand::OuterPosition(cropped.min / zoom)));
        if lock {
            assert!(!commands.contains(&ViewportCommand::Resizable(true)));
            assert!(app.session.pins[&1].locked());
        }
    }
}

#[test]
fn native_editor_routes_queued_image_clipboard_events_to_marks_and_never_cuts_the_pin() {
    use snip2pin::editor::{ClipboardAction, Mark, MarkStyle, Selection, Tool};
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        app.begin_editor(1, ui.ctx());
        let shared = ui::editor::get(ui.ctx(), 1).unwrap();
        let generation = shared.lock().unwrap().generation;
        {
            let mut session = shared.lock().unwrap();
            session.document.add(Mark {
                tool: Tool::Rectangle,
                points: vec![egui::pos2(0.0, 0.0), egui::pos2(2.0, 3.0)],
                style: MarkStyle {
                    color: egui::Color32::RED,
                    line_width: 1.0,
                    ..Default::default()
                },
                text: String::new(),
                text_box: Default::default(),
                transform: Default::default(),
            });
            session.selected = Some(Selection::Mark(0));
        }
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: false },
                Default::default(),
            ),
            ui.ctx(),
        );
        app.handle_event(
            super::clipboard::paste_event(Some(Arc::new(egui::ColorImage::filled(
                [30, 40],
                egui::Color32::BLUE,
            )))),
            ui.ctx(),
        );
        assert_eq!(shared.lock().unwrap().document.revision().marks.len(), 2);
        assert_eq!(app.session.pins.len(), 1);
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: true },
                Default::default(),
            ),
            ui.ctx(),
        );
        assert_eq!(app.session.pins.len(), 1);
        assert_eq!(shared.lock().unwrap().document.revision().marks.len(), 1);
        app.handle_event(super::clipboard::paste_event(None), ui.ctx());
        assert_eq!(shared.lock().unwrap().document.revision().marks.len(), 2);
        app.end_editor(EditExit::Cancel, ui.ctx());
        app.editor_command(
            1,
            generation,
            ui::editor::Command::Clipboard(ClipboardAction::Paste),
            ui.ctx(),
        );
        assert!(Arc::ptr_eq(
            &app.session.pins[&1].content.bitmap().pixels,
            &original
        ));
        assert_eq!(app.session.pins.len(), 1);
    });
    output.textures_delta.clear();
    assert!(
        output.platform_output.commands.is_empty(),
        "object clipboard never writes to the OS clipboard"
    );
}

#[test]
fn paste_from_another_native_pin_does_not_enter_the_open_editor() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    add_second_test_pin(&mut app);
    let mut setup = ctx.run_ui(Default::default(), |ui| {
        app.begin_editor(1, ui.ctx());
        app.show_pins(ui.ctx());
    });
    setup.textures_delta.clear();
    let child = pin_id(2);
    let paint = setup.viewport_output[&child]
        .viewport_ui_cb
        .as_ref()
        .unwrap();
    let image = Arc::new(egui::ColorImage::filled([12, 16], egui::Color32::BLUE));
    let mut input = egui::RawInput {
        viewport_id: child,
        events: vec![egui::Event::PasteImage(image.clone())],
        ..Default::default()
    };
    input.viewports.entry(child).or_default().focused = Some(true);
    let mut output = ctx.run_ui(input, |ui| paint(ui));
    output.textures_delta.clear();
    let _ = ctx.run_logic(&Default::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert_eq!(app.session.pins.len(), 3);
    assert_eq!(app.session.pins[&3].content.bitmap().pixels, image);
    assert!(ui::editor::active(&ctx, 1));
}

#[test]
fn dragging_the_native_toolbar_uses_screen_pointer_coordinates_and_never_snaps_back() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let original_pin = app.session.pins[&1].window.initial;
    let image = egui::Rect::from_min_size(egui::pos2(300.0, 200.0), egui::vec2(300.0, 200.0));
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));
    app.session.pins.get_mut(&1).unwrap().window.work_areas = Arc::from([area]);
    let mut root = egui::RawInput::default();
    root.viewports.insert(
        pin_id(1),
        egui::ViewportInfo {
            inner_rect: Some(image),
            native_pixels_per_point: Some(1.0),
            ..Default::default()
        },
    );
    let mut setup = ctx.run_ui(root.clone(), |ui| {
        app.begin_editor(1, ui.ctx());
        app.show_editor(ui.ctx());
    });
    setup.textures_delta.clear();
    let palette_id = app.session.editor().unwrap().viewport();
    let palette = &setup.viewport_output[&palette_id];
    let size = palette.builder.inner_size.unwrap();
    let initial = palette.builder.position.unwrap();
    let callback = palette.viewport_ui_cb.as_ref().unwrap();
    let press = egui::pos2(12.0, 22.0);
    let mut moved = None;
    for events in [
        vec![egui::Event::PointerMoved(press)],
        vec![egui::Event::PointerButton {
            pos: press,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        vec![egui::Event::PointerMoved(egui::pos2(-250.0, -500.0))],
    ] {
        let mut input = root.clone();
        input.viewport_id = palette_id;
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
        input.viewports.insert(
            palette_id,
            egui::ViewportInfo {
                inner_rect: Some(egui::Rect::from_min_size(initial, size)),
                focused: Some(true),
                native_pixels_per_point: Some(1.0),
                ..Default::default()
            },
        );
        input.events = events;
        let mut child = ctx.run_ui(input, |ui| callback(ui));
        child.textures_delta.clear();
        let mut output = ctx.run_ui(root.clone(), |ui| {
            while let Ok(event) = app.events.try_recv() {
                if let Event::Pin(
                    PinAction::Editor(_, _, ui::editor::Command::PositionToolbar(position)),
                    _,
                ) = event
                {
                    moved = Some(position);
                }
                app.handle_event(event, ui.ctx());
            }
            app.show_editor(ui.ctx());
        });
        output.textures_delta.clear();
        if let Some(position) = moved {
            assert!(
                output.viewport_output[&palette_id]
                    .commands
                    .contains(&ViewportCommand::OuterPosition(position))
            );
        }
    }
    let position = moved.expect("the handle must dispatch a constrained toolbar move");
    assert_eq!(position, egui::Pos2::ZERO);
    root.viewports.insert(
        palette_id,
        egui::ViewportInfo {
            inner_rect: Some(egui::Rect::from_min_size(position, size)),
            native_pixels_per_point: Some(1.0),
            ..Default::default()
        },
    );
    let mut child_input = root.clone();
    child_input.viewport_id = palette_id;
    child_input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
    for events in [
        vec![
            egui::Event::WindowFocused(false),
            egui::Event::WindowFocused(true),
            egui::Event::PointerMoved(egui::pos2(80.0, 90.0)),
        ],
        vec![egui::Event::PointerMoved(egui::pos2(100.0, 95.0))],
    ] {
        child_input.events = events;
        let mut child = ctx.run_ui(child_input.clone(), |ui| callback(ui));
        child.textures_delta.clear();
        assert!(
            app.events.try_iter().all(|event| !matches!(
                event,
                Event::Pin(
                    PinAction::Editor(_, _, ui::editor::Command::PositionToolbar(_)),
                    _
                )
            )),
            "the old press cannot move the toolbar after a focus loss"
        );
    }
    let mut output = ctx.run_ui(root, |ui| app.show_editor(ui.ctx()));
    output.textures_delta.clear();
    assert!(
        !output.viewport_output[&palette_id]
            .commands
            .iter()
            .any(|command| matches!(command, ViewportCommand::OuterPosition(_))),
        "idle redraw must preserve the observed user placement"
    );
    assert_eq!(app.session.pins[&1].window.initial, original_pin);
}

#[test]
fn toolbar_click_opens_an_outside_style_viewport_and_cancel_releases_both_callbacks() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    ctx.global_style_mut(|style| {
        style.interaction.tooltip_delay = 0.0;
        style.interaction.show_tooltips_only_when_still = false;
    });
    let mut app = tiny_pin_app(&ctx);
    let image = egui::Rect::from_min_size(egui::pos2(300.0, 200.0), egui::vec2(300.0, 200.0));
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));
    platform::viewport_tooltip::configure_x11(&ctx, || Arc::from([area]));
    app.session.pins.get_mut(&1).unwrap().window.work_areas = Arc::from([area]);
    let mut root = egui::RawInput::default();
    root.viewports.insert(
        pin_id(1),
        egui::ViewportInfo {
            inner_rect: Some(image),
            native_pixels_per_point: Some(1.0),
            ..Default::default()
        },
    );
    let mut setup = ctx.run_ui(root.clone(), |ui| {
        app.begin_editor(1, ui.ctx());
        app.show_editor(ui.ctx());
    });
    setup.textures_delta.clear();
    let palette_id = app.session.editor().unwrap().viewport();
    let palette = &setup.viewport_output[&palette_id];
    let size = palette.builder.inner_size.unwrap();
    let toolbar = egui::Rect::from_min_size(palette.builder.position.unwrap(), size);
    assert!(size.y < 50.0, "the complete toolbar is one row");
    let callback = palette.viewport_ui_cb.as_ref().unwrap();
    // Six 32-point tools, gaps and a separator precede the style button.
    let point = egui::pos2(259.0, 22.0);
    for events in [
        vec![egui::Event::PointerMoved(point)],
        vec![],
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
    ] {
        let mut input = root.clone();
        input.viewport_id = palette_id;
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
        input.viewports.insert(
            palette_id,
            egui::ViewportInfo {
                inner_rect: Some(toolbar),
                focused: Some(true),
                native_pixels_per_point: Some(1.0),
                ..Default::default()
            },
        );
        let hovering = events.is_empty();
        input.events = events;
        let mut output = ctx.run_ui(input, |ui| callback(ui));
        output.textures_delta.clear();
        if hovering {
            let hint = output
                .viewport_output
                .values()
                .find(|child| child.parent == palette_id)
                .expect("the style hint must escape the single-row toolbar");
            assert_eq!(hint.builder.mouse_passthrough, Some(true));
            assert_eq!(hint.builder.active, Some(false));
            let bounds = egui::Rect::from_min_size(
                hint.builder.position.unwrap(),
                hint.builder.inner_size.unwrap(),
            );
            assert!(!toolbar.contains_rect(bounds));
            assert!(!bounds.contains(toolbar.min + point.to_vec2()));
        }
    }
    let shared = ui::editor::get(&ctx, 1).unwrap();
    assert!(shared.lock().unwrap().style_open);
    root.viewports.insert(
        palette_id,
        egui::ViewportInfo {
            inner_rect: Some(toolbar),
            native_pixels_per_point: Some(1.0),
            ..Default::default()
        },
    );
    let mut output = ctx.run_ui(root.clone(), |ui| {
        while let Ok(event) = app.events.try_recv() {
            app.handle_event(event, ui.ctx());
        }
        app.show_editor(ui.ctx());
    });
    output.textures_delta.clear();
    let styles_id = app.session.editor().unwrap().styles_viewport();
    let style = &output.viewport_output[&styles_id];
    let rect = egui::Rect::from_min_size(
        style.builder.position.unwrap(),
        style.builder.inner_size.unwrap(),
    );
    assert!(area.contains_rect(rect));
    assert!(!rect.intersect(image).is_positive());
    assert!(!rect.intersect(toolbar).is_positive());
    let styles_callback = style.viewport_ui_cb.as_ref().unwrap().clone();
    let generation = shared.lock().unwrap().generation;
    let mut first_style_frame = root.clone();
    first_style_frame.viewport_id = styles_id;
    first_style_frame.focused = false;
    first_style_frame.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, rect.size()));
    first_style_frame.viewports.insert(
        styles_id,
        egui::ViewportInfo {
            inner_rect: Some(rect),
            focused: Some(false),
            ..Default::default()
        },
    );
    first_style_frame.events = vec![egui::Event::WindowFocused(false)];
    let mut first_style_frame = ctx.run_ui(first_style_frame, |ui| styles_callback(ui));
    first_style_frame.textures_delta.clear();
    assert!(
        shared.lock().unwrap().style_open,
        "an inactive native style viewport must survive its initial unfocused frame"
    );
    let mut blur_input = root.clone();
    blur_input.viewport_id = styles_id;
    blur_input.focused = false;
    blur_input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, rect.size()));
    blur_input.viewports.insert(
        styles_id,
        egui::ViewportInfo {
            inner_rect: Some(rect),
            focused: Some(false),
            ..Default::default()
        },
    );
    blur_input.events = vec![
        egui::Event::WindowFocused(true),
        egui::Event::WindowFocused(false),
    ];
    let mut blurred = ctx.run_ui(blur_input.clone(), |ui| styles_callback(ui));
    blurred.textures_delta.clear();
    assert!(
        !shared.lock().unwrap().style_open,
        "the style popup must dismiss even when focus arrives and leaves in one batch"
    );
    root.viewports.insert(
        styles_id,
        egui::ViewportInfo {
            inner_rect: Some(rect),
            native_pixels_per_point: Some(1.0),
            ..Default::default()
        },
    );
    let mut dismissed = ctx.run_ui(root.clone(), |ui| app.show_editor(ui.ctx()));
    dismissed.textures_delta.clear();
    assert!(
        dismissed
            .viewport_output
            .get(&styles_id)
            .is_none_or(|output| { output.commands.contains(&ViewportCommand::Close) })
    );

    shared.lock().unwrap().style_open = true;
    let mut reopened = ctx.run_ui(root.clone(), |ui| app.show_editor(ui.ctx()));
    reopened.textures_delta.clear();
    let reopened_id = app.session.editor().unwrap().styles_viewport();
    assert_ne!(
        reopened_id, styles_id,
        "reopening starts a fresh style viewport"
    );
    assert!(
        reopened.viewport_output[&reopened_id]
            .viewport_ui_cb
            .is_some()
    );
    let mut late = ctx.run_ui(blur_input, |ui| styles_callback(ui));
    late.textures_delta.clear();
    assert!(
        shared.lock().unwrap().style_open,
        "the dismissed callback cannot close a reopened panel in the same edit"
    );
    let mut closed = ctx.run_ui(root.clone(), |ui| {
        app.end_editor(EditExit::Cancel, ui.ctx())
    });
    closed.textures_delta.clear();
    for viewport in [palette_id, reopened_id] {
        assert!(
            closed
                .viewport_output
                .get(&viewport)
                .is_none_or(|output| output.commands.contains(&ViewportCommand::Close)),
            "ending the editor must remove the viewport or explicitly close it"
        );
    }
    assert!(!shared.lock().unwrap().style_open);
    let mut output = ctx.run_ui(root, |ui| {
        app.begin_editor(1, ui.ctx());
        assert_ne!(shared.lock().unwrap().generation, generation);
        styles_callback(ui);
    });
    output.textures_delta.clear();
    assert!(
        !shared.lock().unwrap().style_open,
        "old callbacks cannot reopen the new editor"
    );
}

#[test]
fn queued_window_commands_are_rejected_after_editing_begins() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        app.begin_editor(1, ui.ctx());
        app.handle_event(
            Event::Pin(
                PinAction::Zoom(
                    1,
                    vec![pin::Zoom::At {
                        factor: 2.0,
                        anchor: pin::ZoomAnchor {
                            fraction: [0.5, 0.5],
                            screen: Some([100.0, 100.0]),
                        },
                    }],
                ),
                PinObservation::ContentSize(ObservedSize {
                    content_size: egui::vec2(3.0, 5.0),
                    native_pixels_per_point: 1.0,
                }),
            ),
            ui.ctx(),
        );
        app.handle_event(
            Event::Pin(
                PinAction::Move(1, [50, 20]),
                PinObservation::OuterPosition(ObservedPosition {
                    outer_origin: egui::pos2(100.0, 100.0),
                    native_pixels_per_point: 1.0,
                }),
            ),
            ui.ctx(),
        );
        app.handle_event(
            Event::Pin(PinAction::Flip(1, true), Default::default()),
            ui.ctx(),
        );
        app.show_pins(ui.ctx());
    });
    output.textures_delta.clear();
    assert_eq!(app.session.pins[&1].content.bitmap().pixels, original);
    assert_eq!(
        app.session.pins[&1].content.orientation,
        pin::Orientation::default()
    );
    assert!(
        output.viewport_output[&pin_id(1)]
            .commands
            .iter()
            .all(|command| !matches!(
                command,
                ViewportCommand::InnerSize(_)
                    | ViewportCommand::OuterPosition(_)
                    | ViewportCommand::StartDrag
                    | ViewportCommand::BeginResize(_)
            ))
    );
}

#[test]
fn native_palette_uses_observed_bounds_and_does_not_change_the_pin_or_reposition_when_idle() {
    for zoom in [1.0, 1.25, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.set_zoom_factor(zoom);
        let mut warmup = ctx.run_ui(Default::default(), |_| {});
        warmup.textures_delta.clear();
        let mut app = tiny_pin_app(&ctx);
        let image = egui::Rect::from_min_size(egui::pos2(-500.0, -400.0), egui::vec2(300.0, 200.0));
        let area =
            egui::Rect::from_min_size(egui::pos2(-1000.0, -800.0), egui::vec2(2000.0, 1600.0));
        app.session.pins.get_mut(&1).unwrap().window.work_areas = Arc::from([area]);
        let initial = app.session.pins[&1].window.initial;
        let mut input = egui::RawInput::default();
        input.viewports.insert(
            pin_id(1),
            egui::ViewportInfo {
                inner_rect: Some(image / zoom),
                native_pixels_per_point: Some(1.0),
                ..Default::default()
            },
        );
        let mut output = ctx.run_ui(input.clone(), |ui| {
            app.begin_editor(1, ui.ctx());
            app.show_pins(ui.ctx());
            app.show_editor(ui.ctx());
        });
        output.textures_delta.clear();
        let palette_id = app.session.editor().unwrap().viewport();
        let palette = &output.viewport_output[&palette_id];
        let visible = egui::Rect::from_min_size(
            palette.builder.position.unwrap(),
            palette.builder.inner_size.unwrap(),
        ) * zoom;
        assert!(area.contains_rect(visible));
        assert!(!visible.intersect(image).is_positive());
        assert_eq!(app.session.pins[&1].window.initial, initial);
        assert!(
            !output.viewport_output[&pin_id(1)]
                .commands
                .iter()
                .any(|command| matches!(
                    command,
                    ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
                ))
        );
        input.viewports.insert(
            palette_id,
            egui::ViewportInfo {
                inner_rect: Some(visible / zoom),
                native_pixels_per_point: Some(1.0),
                ..Default::default()
            },
        );
        let mut output = ctx.run_ui(input, |ui| {
            app.show_pins(ui.ctx());
            app.show_editor(ui.ctx());
        });
        output.textures_delta.clear();
        assert!(
            !output.viewport_output[&palette_id]
                .commands
                .iter()
                .any(|command| matches!(
                    command,
                    ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
                ))
        );
    }
}

#[test]
fn edit_apply_updates_pixels_once_and_cancel_lock_and_stale_commands_preserve_them() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let image = egui::Rect::from_min_size(egui::pos2(-200.0, 80.0), egui::vec2(90.0, 150.0));
    let mut input = egui::RawInput::default();
    input.viewports.insert(
        pin_id(1),
        egui::ViewportInfo {
            inner_rect: Some(image),
            native_pixels_per_point: Some(1.0),
            ..Default::default()
        },
    );
    let mut output = ctx.run_ui(input.clone(), |ui| {
        app.handle_event(
            Event::Pin(PinAction::EditPin(1), Default::default()),
            ui.ctx(),
        );
        let shared = ui::editor::get(ui.ctx(), 1).unwrap();
        let mut session = shared.lock().unwrap();
        let generation = session.generation;
        session.document.crop(egui::Rect::from_min_max(
            egui::pos2(1.0, 1.0),
            egui::pos2(3.0, 4.0),
        ));
        drop(session);
        app.editor_command(1, generation, ui::editor::Command::Apply, ui.ctx());
        assert_eq!(
            app.session.pins[&1].content.bitmap().pixels.resolution(),
            [2, 3]
        );
        assert_eq!(
            app.session.pins[&1].content.bitmap().pixels[(0, 0)],
            original[(1, 1)]
        );
        assert!(!ui::editor::active(ui.ctx(), 1));
        app.begin_editor(1, ui.ctx());
        assert_ne!(shared.lock().unwrap().generation, generation);
        app.editor_command(1, generation, ui::editor::Command::Apply, ui.ctx());
        assert!(
            app.session.editor().is_some(),
            "stale palette cannot finish the next transaction"
        );
        shared.lock().unwrap().document.undo();
        app.end_editor(EditExit::Cancel, ui.ctx());
        assert_eq!(
            app.session.pins[&1].content.bitmap().pixels.resolution(),
            [2, 3]
        );
        app.begin_editor(1, ui.ctx());
        app.show_pins(ui.ctx());
    });
    output.textures_delta.clear();
    assert!(
        output.viewport_output[&pin_id(1)]
            .commands
            .contains(&ViewportCommand::InnerSize(egui::vec2(60.0, 90.0)))
    );
    assert_eq!(original.resolution(), [3, 5]);

    let transition = ctx.run_logic(&input, |ctx| {
        app.set_pin_locked(1, true, ctx);
        assert!(!ui::editor::active(ctx, 1));
        app.begin_editor(1, ctx);
        assert!(!ui::editor::active(ctx, 1));
    });
    assert!(
        !transition
            .viewport_commands
            .get(&pin_id(1))
            .is_some_and(|commands| { commands.contains(&ViewportCommand::Resizable(true)) }),
        "locking an edited pin must keep its resize constraint"
    );
}

#[test]
fn closing_a_pin_releases_its_edit_while_the_panel_callbacks_remain() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.session.pins[&1]
        .window
        .first_frame_drawn
        .store(true, Ordering::Release);
    let source = Arc::downgrade(&app.session.pins[&1].content.bitmap().pixels);
    let viewport = pin_id(1);
    let mut input = egui::RawInput::default();
    input.viewports.insert(
        viewport,
        egui::ViewportInfo {
            inner_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(60.0, 90.0),
            )),
            native_pixels_per_point: Some(1.0),
            ..Default::default()
        },
    );
    let mut setup = ctx.run_ui(input.clone(), |ui| {
        app.begin_editor(1, ui.ctx());
        ui::editor::get(ui.ctx(), 1)
            .unwrap()
            .lock()
            .unwrap()
            .style_open = true;
        app.show_editor(ui.ctx());
    });
    setup.textures_delta.clear();
    let panels = setup
        .viewport_output
        .iter()
        .filter_map(|(&id, panel)| panel.viewport_ui_cb.as_ref().map(|callback| (id, callback)))
        .collect::<Vec<_>>();
    assert_eq!(panels.len(), 2);
    // A callback may have upgraded its weak reference just before the close.
    let active_edit = ui::editor::get(&ctx, 1).unwrap();
    let output = ctx.run_logic(&input, |ctx| {
        app.close_pin(1, ctx);
    });
    assert_eq!(
        output.viewport_commands[&viewport],
        [ViewportCommand::Close]
    );
    assert!(app.session.editor().is_none());
    assert!(ui::editor::get(&ctx, 1).is_none());
    for (id, callback) in panels {
        input.viewport_id = id;
        input.viewports.entry(id).or_default();
        let mut late = ctx.run_ui(input.clone(), |ui| callback(ui));
        late.textures_delta.clear();
        assert!(late.shapes.is_empty());
    }
    drop(active_edit);
    assert!(source.upgrade().is_none());
}
