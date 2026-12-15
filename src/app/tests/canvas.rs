use super::*;
use egui::{ColorImage, ViewportCommand};
use idea2crate_virtual_desktop::BrowserSession;
use snip2pin::pin::{PinBitmap, PinContent};
use snip2pin::ui::editor as editor_view;
use std::sync::Arc;
#[path = "canvas_clipboard.rs"]
mod clipboard;
#[path = "canvas_editor.rs"]
mod editor;

fn sandbox(ctx: &egui::Context) -> BrowserHost {
    ctx.set_embed_viewports(false);
    BrowserSession::install(ctx);
    let mut sandbox = BrowserHost::new(ctx, Locale::English);
    for _ in 0..2 {
        sandbox.session.pins.create(|id| {
            Pin::new(
                PinContent::new(PinBitmap::upload(
                    ctx,
                    id,
                    Arc::new(ColorImage::filled([32, 24], egui::Color32::WHITE)),
                )),
                Rect::from_min_size(
                    egui::pos2(700.0, id as f32 * 150.0),
                    egui::vec2(120.0, 80.0),
                ),
            )
        });
    }
    sandbox
}

fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn frame(
    ctx: &egui::Context,
    sandbox: &mut BrowserHost,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 800.0))),
            events,
            ..Default::default()
        },
        |ui| sandbox.show(ui),
    );
    output.textures_delta.clear();
    output
}

#[test]
fn menu_and_recording_own_input_until_the_end_of_the_frame() {
    for recording in [false, true] {
        let ctx = egui::Context::default();
        let mut sandbox = sandbox(&ctx);
        let _ = frame(&ctx, &mut sandbox, vec![]);
        if recording {
            sandbox.session.launcher.recording.start();
        }
        if !recording {
            sandbox.pin_action(pin_view::Action::MenuPin(1, egui::pos2(600.0, 400.0)), &ctx);
        }
        let output = frame(
            &ctx,
            &mut sandbox,
            vec![key(egui::Key::ArrowRight), key(egui::Key::Plus)],
        );
        assert!(output.viewport_output.values().all(|viewport| {
            !viewport.commands.iter().any(|command| {
                matches!(
                    command,
                    ViewportCommand::OuterPosition(_) | ViewportCommand::InnerSize(_)
                )
            })
        }));
        let _ = frame(&ctx, &mut sandbox, vec![key(egui::Key::Escape)]);
        assert_eq!(
            sandbox.session.pins.len(),
            2,
            "Escape dismisses the active interaction"
        );
        assert!(
            !sandbox.session.launcher.recording.active()
                && pin_view::MenuInput::current(&ctx).is_none()
        );
    }
}

#[test]
fn recording_a_shortcut_cannot_start_capture_on_a_repeated_layout_pass() {
    let ctx = egui::Context::default();
    let mut sandbox = sandbox(&ctx);
    let _ = frame(&ctx, &mut sandbox, vec![]);
    sandbox.session.launcher.recording.start();
    let shortcut = |pressed| egui::Event::Key {
        key: egui::Key::Q,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
    };
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(sandbox.desktop_layout.bounds),
            events: vec![shortcut(true)],
            ..Default::default()
        },
        |ui| {
            sandbox.show(ui);
            if ui.ctx().current_pass_index() == 0 {
                ui.ctx()
                    .request_discard("exercise repeated shortcut layout");
            }
        },
    );
    output.textures_delta.clear();
    assert_eq!(output.platform_output.num_completed_passes, 2);
    assert!(!sandbox.session.launcher.recording.active());
    assert!(
        !sandbox.capture_phase.active(),
        "recording is not a capture gesture"
    );
    let _ = screenshot_callback(frame(
        &ctx,
        &mut sandbox,
        vec![shortcut(false), shortcut(true)],
    ));
}

#[test]
fn cancelled_capture_cannot_accept_a_late_canvas_image_even_in_the_same_frame() {
    let ctx = egui::Context::default();
    let mut sandbox = sandbox(&ctx);
    let _ = frame(&ctx, &mut sandbox, vec![]);
    sandbox.capture_command(&ctx);
    let old_callback = screenshot_callback(frame(&ctx, &mut sandbox, vec![]));
    let _ = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(sandbox.desktop_layout.bounds),
            events: vec![key(egui::Key::Escape)],
            ..Default::default()
        },
        |ui| {
            sandbox.show(ui);
            assert!(!sandbox.capture_phase.active());
            sandbox.begin_editor(1, ui.ctx());
            assert!(!editor_view::active(ui.ctx(), 1));
            sandbox.capture_command(ui.ctx());
            assert!(
                !sandbox.capture_phase.active(),
                "the cancelled capture still owns this frame"
            );
        },
    );
    let _ = frame(&ctx, &mut sandbox, vec![]);
    sandbox.capture_command(&ctx);
    let current_callback = screenshot_callback(frame(&ctx, &mut sandbox, vec![]));
    let image = || Arc::new(ColorImage::filled([100, 80], egui::Color32::WHITE));
    let abandoned = image();
    let weak = Arc::downgrade(&abandoned);
    old_callback.complete(abandoned);
    assert!(
        weak.upgrade().is_none(),
        "cancelled callbacks release their pixels"
    );
    let _ = frame(&ctx, &mut sandbox, vec![]);
    assert!(matches!(sandbox.capture_phase, CapturePhase::Reading(_)));
    current_callback.clone().complete(image());
    let _ = frame(&ctx, &mut sandbox, vec![]);
    assert!(matches!(sandbox.capture_phase, CapturePhase::Selecting(_)));
    let _ = frame(&ctx, &mut sandbox, vec![key(egui::Key::Escape)]);
    current_callback.complete(image());
    let _ = frame(&ctx, &mut sandbox, vec![]);
    assert!(
        !sandbox.capture_phase.active(),
        "duplicate results cannot reopen capture"
    );
    assert_eq!(sandbox.session.pins.len(), 2);
}

#[test]
fn an_abandoned_canvas_capture_keeps_pins_and_clipboard_and_can_retry() {
    // A dropped sender fails immediately. A result already queued when the
    // deadline passes must also be discarded and release its pixels.
    for queued in [false, true] {
        let ctx = egui::Context::default();
        let mut sandbox = sandbox(&ctx);
        let session = BrowserSession::install(&ctx);
        let clipboard = Arc::new(ColorImage::filled([10, 8], egui::Color32::RED));
        session.set_image(Some(clipboard.clone()));
        let _ = frame(&ctx, &mut sandbox, vec![]);
        let pin = sandbox.session.pins[&1].window;
        sandbox.capture_command(&ctx);
        let callback = screenshot_callback(frame(&ctx, &mut sandbox, vec![]));
        let queued_pixels = if queued {
            let image = Arc::new(ColorImage::filled([100, 80], egui::Color32::WHITE));
            let pixels = Arc::downgrade(&image);
            callback.complete(image);
            Some(pixels)
        } else {
            drop(callback);
            None
        };
        let elapsed = if queued { 10.0 } else { 0.1 };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 800.0))),
                time: Some(ctx.time() + elapsed),
                ..Default::default()
            },
            |ui| sandbox.show(ui),
        );
        output.textures_delta.clear();
        if let Some(pixels) = queued_pixels {
            assert!(
                pixels.upgrade().is_none(),
                "expired pixels must be released"
            );
        }
        assert_eq!(
            sandbox.session.message,
            Some(Text::CaptureReadbackFailed.into())
        );
        assert_eq!(sandbox.session.pins[&1].window, pin);
        assert_eq!(session.image(), Some(clipboard));

        let key = egui::Key::Num2;
        let modifiers = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
        sandbox.session.launcher.preferences.binding =
            snip2pin::settings::Binding::from_key(key, modifiers).unwrap();
        let retry = screenshot_callback(frame(
            &ctx,
            &mut sandbox,
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
        ));
        let captured = Arc::new(ColorImage::filled([100, 80], egui::Color32::WHITE));
        retry.complete(captured.clone());
        let _ = frame(&ctx, &mut sandbox, vec![]);
        let pos = egui::pos2(900.0, 650.0);
        let events = [true, false]
            .map(|pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            })
            .into();
        let _ = frame(&ctx, &mut sandbox, events);
        assert_eq!(sandbox.session.pins.len(), 3);
        assert_eq!(session.image(), Some(captured));
    }
}

fn screenshot_callback(mut output: egui::FullOutput) -> egui::ScreenshotCallback {
    output.textures_delta.clear();
    let mut callbacks = output
        .viewport_output
        .into_values()
        .flat_map(|viewport| viewport.commands)
        .filter_map(|command| {
            if let ViewportCommand::Screenshot(callback) = command {
                Some(callback)
            } else {
                None
            }
        });
    let callback = callbacks.next().expect("canvas screenshot callback");
    assert!(
        callbacks.next().is_none(),
        "one callback per capture request"
    );
    callback
}

#[test]
fn canvas_callback_survives_repeated_layout_and_escape_discards_ready_pixels() {
    for cancel in [false, true] {
        let ctx = egui::Context::default();
        let mut sandbox = sandbox(&ctx);
        let _ = frame(&ctx, &mut sandbox, vec![]);
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                if ui.ctx().current_pass_index() == 0 {
                    sandbox.capture_command(ui.ctx());
                    ui.ctx().request_discard("repeat the capture-start layout");
                }
                sandbox.show(ui);
            },
        );
        assert_eq!(output.platform_output.num_completed_passes, 2);
        let callback = screenshot_callback(output);
        let pixels = Arc::new(ColorImage::filled([100, 80], egui::Color32::WHITE));
        let weak = Arc::downgrade(&pixels);
        callback.complete(pixels);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(sandbox.desktop_layout.bounds),
                events: if cancel {
                    vec![key(egui::Key::Escape)]
                } else {
                    vec![]
                },
                ..Default::default()
            },
            |ui| {
                sandbox.show(ui);
                if cancel && ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("repeat the capture-cancel layout");
                }
            },
        );
        output.textures_delta.clear();
        if cancel {
            assert_eq!(output.platform_output.num_completed_passes, 2);
        }
        assert_eq!(sandbox.capture_phase.active(), !cancel);
        assert_eq!(weak.upgrade().is_some(), !cancel);
        let _ = frame(&ctx, &mut sandbox, vec![]);
        assert_eq!(sandbox.capture_phase.active(), !cancel);
        assert_eq!(sandbox.session.pins.len(), 2);
    }
}

#[test]
fn frozen_pixels_are_released_on_cancel_or_pin_creation_and_placement_matches_the_preview() {
    for cancel in [false, true] {
        let ctx = egui::Context::default();
        let mut sandbox = sandbox(&ctx);
        let _ = frame(&ctx, &mut sandbox, vec![]);
        sandbox.capture_command(&ctx);
        let callback = screenshot_callback(frame(&ctx, &mut sandbox, vec![]));
        let source = Arc::new(ColorImage::filled([200, 160], egui::Color32::WHITE));
        let weak = Arc::downgrade(&source);
        callback.complete(source);
        let _ = frame(&ctx, &mut sandbox, vec![]);
        assert!(matches!(sandbox.capture_phase, CapturePhase::Selecting(_)));
        assert!(weak.upgrade().is_some());
        if cancel {
            let _ = frame(&ctx, &mut sandbox, vec![key(egui::Key::Escape)]);
        } else {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let start = egui::pos2(940.0, 740.0);
            let end = egui::pos2(900.0, 700.0);
            let _ = frame(
                &ctx,
                &mut sandbox,
                vec![egui::Event::PointerMoved(start), button(start, true)],
            );
            let _ = frame(&ctx, &mut sandbox, vec![egui::Event::PointerMoved(end)]);
            let _ = frame(&ctx, &mut sandbox, vec![button(end, false)]);
            let pin = &sandbox.session.pins[&3];
            assert_eq!(pin.window, Rect::from_min_size(end, egui::vec2(40.0, 40.0)));
            assert_eq!(
                pin.content.bitmap().texture.resolution(),
                [8, 8],
                "display units cannot overwrite source pixels"
            );
        }
        assert!(!sandbox.capture_phase.active());
        let _ = frame(&ctx, &mut sandbox, vec![]);
        assert!(
            weak.upgrade().is_none(),
            "finished captures cannot retain full desktop pixels"
        );
        assert_eq!(sandbox.session.pins.len(), if cancel { 2 } else { 3 });
    }
}

#[test]
fn system_theme_updates_the_auto_icon_without_changing_preferences_or_pins() {
    let ctx = egui::Context::default();
    let mut sandbox = sandbox(&ctx);
    let preferences = sandbox.session.launcher.preferences;
    let mut previous = None;
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let mut output = ctx.run_ui(
            egui::RawInput {
                system_theme: Some(theme),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 800.0))),
                ..Default::default()
            },
            |ui| sandbox.show(ui),
        );
        let texture = sandbox.session.launcher.icon_texture().unwrap().id();
        let image = output.textures_delta.set[&texture][0].image.clone();
        if let Some((previous_texture, previous_image)) = previous {
            assert_eq!(texture, previous_texture);
            assert!(image != previous_image);
        }
        previous = Some((texture, image));
        output.textures_delta.clear();
        assert_eq!(sandbox.session.launcher.preferences, preferences);
        assert_eq!(sandbox.session.pins.len(), 2);
    }
}

#[test]
fn locks_guard_stale_actions_and_closing_releases_shared_ui_state() {
    let ctx = egui::Context::default();
    let mut sandbox = sandbox(&ctx);
    let _ = frame(&ctx, &mut sandbox, vec![]);
    let original = sandbox.session.pins[&1].window;
    let original_texture = sandbox.session.pins[&1].content.bitmap().texture.id();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        sandbox.pin_action(pin_view::Action::ToggleLock(1), ui.ctx());
        for action in [
            pin_view::Action::ClosePin(1),
            pin_view::Action::Zoom(1, vec![pin::Zoom::In]),
            pin_view::Action::Move(1, [50, 50]),
        ] {
            sandbox.pin_action(action, ui.ctx());
        }
        assert_eq!(sandbox.session.pins.len(), 2);
        assert_eq!(sandbox.session.pins[&1].window, original);
        assert_eq!(
            sandbox.session.pins[&1].content.bitmap().texture.id(),
            original_texture
        );
        sandbox.pin_action(pin_view::Action::UnlockHint(1), ui.ctx());
    });
    assert!(output.viewport_output.values().all(|viewport| {
        !viewport.commands.iter().any(|command| {
            matches!(
                command,
                ViewportCommand::Close
                    | ViewportCommand::OuterPosition(_)
                    | ViewportCommand::InnerSize(_)
            )
        })
    }));
    output.textures_delta.clear();
    let hint_visible = |sandbox: &mut BrowserHost| {
        let label = snip2pin::ui::screen_hint::unlock_text(&ctx);
        frame(&ctx, sandbox, vec![]).shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == label),
        )
    };
    assert!(hint_visible(&mut sandbox));
    for _ in 0..2 {
        sandbox.pin_action(pin_view::Action::ToggleLock(1), &ctx);
    }
    assert!(
        !hint_visible(&mut sandbox),
        "relocking cannot revive the old notice"
    );
    sandbox.pin_action(pin_view::Action::UnlockAll, &ctx);
    sandbox.pin_action(pin_view::Action::MenuPin(1, egui::pos2(600.0, 400.0)), &ctx);
    sandbox.close_pin(1, &ctx);
    assert!(pin_view::MenuInput::current(&ctx).is_none());
    assert_eq!(
        sandbox.session.pins.keys().copied().collect::<Vec<_>>(),
        [2]
    );
    let clipboard = BrowserSession::install(&ctx);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        sandbox.pin_action(
            pin_view::Action::TransferImage { id: 1, cut: false },
            ui.ctx(),
        );
    });
    output.textures_delta.clear();
    assert!(
        clipboard.image().is_none(),
        "closed pins cannot copy pixels"
    );
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        sandbox.pin_action(
            pin_view::Action::TransferImage { id: 2, cut: false },
            ui.ctx(),
        );
    });
    assert_eq!(
        clipboard.image().as_ref(),
        Some(&sandbox.session.pins[&2].content.bitmap().pixels)
    );
    output.textures_delta.clear();
}
