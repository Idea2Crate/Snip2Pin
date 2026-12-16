use super::*;

#[test]
fn a_paste_queued_after_capture_started_cannot_create_a_pin() {
    let ctx = egui::Context::default();
    let mut sandbox = sandbox(&ctx);
    let _ = frame(&ctx, &mut sandbox, vec![]);
    sandbox.window_actions.lock().extend([
        WindowAction::Capture,
        WindowAction::Pin(pin_view::Action::Paste {
            image: Some(Arc::new(ColorImage::filled([4, 3], egui::Color32::GREEN))),
            source_pin: Some(1),
        }),
    ]);
    let _ = frame(&ctx, &mut sandbox, vec![]);
    assert!(sandbox.capture_phase.active());
    assert_eq!(sandbox.session.pins.len(), 2);
}

#[test]
fn copying_text_from_a_locked_pin_returns_all_recognized_lines() {
    let ctx = egui::Context::default();
    let mut sandbox = sandbox(&ctx);
    let session = BrowserSession::install(&ctx);
    let pin = sandbox.session.pins.get_mut(&1).unwrap();
    pin.content.set_locked(true);
    pin.content.bitmap().finish_recognition(Some(pin::ImageText(
        ["First note", "订单汇总"]
            .map(|text| pin::TextLine {
                text: text.into(),
                bounds: Rect::ZERO,
                spans: vec![],
            })
            .into(),
    )));
    session.set_image(Some(pin.content.bitmap().pixels.clone()));
    let _ = frame(&ctx, &mut sandbox, vec![]);

    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        sandbox.pin_action(
            pin_view::Action::from_menu(1, pin::MenuCommand::CopyText),
            ui.ctx(),
        );
    });
    output.textures_delta.clear();

    assert_eq!(session.text().as_deref(), Some("First note\n订单汇总"));
    assert!(session.image().is_none());
    assert!(output.platform_output.commands.is_empty());
}

#[test]
fn a_delayed_text_copy_cannot_replace_the_clipboard_after_editing_the_pin() {
    let ctx = egui::Context::default();
    let mut sandbox = sandbox(&ctx);
    let session = BrowserSession::install(&ctx);
    let recognized = |text: &str| {
        pin::ImageText(vec![pin::TextLine {
            text: text.into(),
            bounds: Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            spans: vec![],
        }])
    };
    sandbox.session.pins[&1]
        .content
        .bitmap()
        .finish_recognition(Some(recognized("Earlier text")));
    let _ = frame(&ctx, &mut sandbox, vec![]);
    let result = sandbox.session.pins[&1].content.bitmap().recognition();
    let source = result.text().unwrap();
    let previous_text = Arc::downgrade(source);
    let delayed = pin_view::Action::CopyImageText {
        id: 1,
        selection: Some(
            pin::ImageTextSelection::new(
                previous_text.clone(),
                source.cursor(egui::pos2(0.0, 0.5)).unwrap(),
                source.cursor(egui::pos2(1.0, 0.5)).unwrap(),
            )
            .unwrap(),
        ),
    };
    drop(result);
    let clipboard = Arc::new(ColorImage::filled([3, 4], egui::Color32::BLUE));
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        sandbox.session.pins.get_mut(&1).unwrap().content = PinContent::new(PinBitmap::upload(
            ui.ctx(),
            1,
            Arc::new(ColorImage::filled([4, 3], egui::Color32::GREEN)),
        ));
        assert!(
            previous_text.upgrade().is_none(),
            "replacing the bitmap releases its text before the next viewport publication"
        );
        sandbox.session.pins[&1]
            .content
            .bitmap()
            .finish_recognition(Some(recognized("Current text")));
        session.set_image(Some(clipboard.clone()));
        sandbox.pin_action(
            pin_view::Action::from_menu(1, pin::MenuCommand::CopyText),
            ui.ctx(),
        );
    });
    output.textures_delta.clear();
    assert_eq!(session.image(), Some(clipboard.clone()));

    let _ = frame(&ctx, &mut sandbox, vec![]);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        sandbox.pin_action(delayed.clone(), ui.ctx());
    });
    output.textures_delta.clear();
    assert_eq!(session.image(), Some(clipboard));
    assert!(session.text().is_none());
}

#[test]
fn oversized_clipboard_image_preserves_existing_pins_and_allows_a_new_paste() {
    let ctx = egui::Context::default();
    let mut sandbox = sandbox(&ctx);
    let session = BrowserSession::install(&ctx);
    sandbox.session.pins.take_unlocked(2);
    let _ = frame(&ctx, &mut sandbox, vec![]);
    sandbox.begin_editor(1, &ctx);
    {
        let shared = snip2pin::ui::editor::get(&ctx, 1).unwrap();
        let mut session = shared.lock().unwrap();
        session.select_tool(snip2pin::editor::Tool::Rectangle);
        session.draw(egui::pos2(2.0, 2.0), Default::default());
        session.drag_to(&ctx, egui::pos2(20.0, 16.0));
        session.finish_drag(true);
    }
    sandbox.end_editor(EditExit::Apply, &ctx);
    sandbox.transfer_pin_image(1, false, &ctx);
    let _ = frame(&ctx, &mut sandbox, vec![]);
    let copied = session.image().unwrap();
    let original = sandbox.session.pins[&1].window;

    let limit = ctx.input(|input| input.max_texture_side);
    let oversized = Arc::new(ColorImage::filled([limit + 1, 1], egui::Color32::WHITE));
    session.set_image(Some(oversized.clone()));
    let _ = frame(
        &ctx,
        &mut sandbox,
        vec![egui::Event::PasteImage(oversized.clone())],
    );
    assert_eq!(sandbox.session.pins.len(), 1);
    assert_eq!(sandbox.session.pins[&1].window, original);
    assert_eq!(sandbox.session.pins[&1].content.bitmap().pixels, copied);
    assert_eq!(session.image().as_ref(), Some(&oversized));
    assert_eq!(
        sandbox.session.message,
        Some(Text::ClipboardImageTooLarge.with(limit))
    );

    session.set_image(Some(copied.clone()));
    let _ = frame(&ctx, &mut sandbox, vec![egui::Event::PasteImage(copied)]);
    assert_eq!(sandbox.session.pins.len(), 2);
    assert_eq!(
        sandbox.session.pins[&3].content.bitmap().pixels,
        sandbox.session.pins[&1].content.bitmap().pixels
    );
    assert!(
        sandbox.session.pins[&3].content.edits().is_none(),
        "the new clipboard image has no prior edit history"
    );
    assert_ne!(
        sandbox.session.pins[&3].window,
        original.translate(egui::vec2(16.0, 16.0))
    );
    assert!(sandbox.session.message.is_none());
}
