use super::*;

pub(super) fn paste_event(image: Option<Arc<egui::ColorImage>>) -> Event {
    Event::Pin(
        PinAction::Paste {
            image,
            source_pin: None,
        },
        PinObservation::default(),
    )
}

fn ocr_pin_app(ctx: &egui::Context) -> (Snip2Pin, mpsc::Receiver<pin::RecognitionCompletion>) {
    let mut app = tiny_pin_app(ctx);
    app.session.pins.get_mut(&1).unwrap().content = pin::PinContent::new(pin::PinBitmap::upload(
        ctx,
        1,
        Arc::new(ColorImage::filled([8, 8], egui::Color32::WHITE)),
    ));
    let (send, jobs) = mpsc::channel();
    app.session.recognition = pin::RecognitionWorker::ready(crate::app::ocr::Worker {
        fixture: Some(send),
    });
    (app, jobs)
}

#[test]
fn model_failure_allows_retry_of_a_queued_pin_after_the_active_pin_closes() {
    use pin::MenuCommand::{self, CopyText, RetryText};

    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let clipboard = BrowserSession::install(&ctx);
    let (mut app, jobs) = ocr_pin_app(&ctx);
    let pixels = Arc::new(ColorImage::filled([64, 48], egui::Color32::BLUE));
    let menu = |app: &Snip2Pin| {
        let recognition = app.session.pins[&2].content.bitmap().recognition();
        let command = MenuCommand::text_action(&recognition);
        (command, command.enabled_in_menu(false, false, &recognition))
    };
    let _ = ctx.run_logic(&Default::default(), |ctx| {
        app.update_text_recognition(ctx);
        let completion = jobs.try_recv().expect("first pin is queued");
        app.handle_event(paste_event(Some(pixels.clone())), ctx);
        assert_eq!(menu(&app), (CopyText, false));
        app.handle_event(Event::Pin(PinAction::ClosePin(1), Default::default()), ctx);
        completion.finish(Err(pin::OcrError::ModelUnavailable));
        app.update_text_recognition(ctx);
        assert_eq!(menu(&app), (RetryText, true));
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 2, cut: false },
                Default::default(),
            ),
            ctx,
        );
        assert_eq!(clipboard.image(), Some(pixels.clone()));

        // Deliver the native retry event and worker result without starting any I/O.
        app.handle_event(
            Event::Pin(PinAction::RetryImageText(2), Default::default()),
            ctx,
        );
        assert_eq!(menu(&app), (CopyText, false));
        app.update_text_recognition(ctx);
        let completion = jobs.try_recv().expect("retry dispatches the queued pin");
        completion.finish(Ok(pin::ImageText(vec![pin::TextLine {
            text: "recognized after retry".into(),
            bounds: egui::Rect::from_min_max(egui::pos2(0.2, 0.2), egui::pos2(0.8, 0.4)),
            spans: vec![],
        }])));
        app.update_text_recognition(ctx);
        assert_eq!(menu(&app), (CopyText, true));
        app.show_pins(ctx);
    });
    let mut output = ctx.run_ui(Default::default(), |ui| {
        app.handle_event(
            Event::Pin(
                PinAction::CopyImageText {
                    id: 2,
                    selection: None,
                },
                Default::default(),
            ),
            ui.ctx(),
        );
    });
    output.textures_delta.clear();
    assert_eq!(clipboard.text().as_deref(), Some("recognized after retry"));
}

#[test]
fn copied_pins_share_recognition_even_if_the_original_closes_before_it_finishes() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let (mut app, jobs) = ocr_pin_app(&ctx);
    let _ = ctx.run_logic(&Default::default(), |ctx| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: false },
                Default::default(),
            ),
            ctx,
        );
        app.handle_event(paste_event(None), ctx);
        app.begin_editor(2, ctx);
        assert!(ui::editor::active(ctx, 2));
        app.update_text_recognition(ctx);
        let completion = jobs.try_recv().expect("unedited pin is eligible");
        ui::editor::get(ctx, 2)
            .unwrap()
            .lock()
            .unwrap()
            .document
            .crop(egui::Rect::from_min_max(
                egui::pos2(0.0, 1.0),
                egui::pos2(4.0, 5.0),
            ));
        app.end_editor(EditExit::Apply, ctx);
        app.handle_event(Event::Pin(PinAction::ClosePin(1), Default::default()), ctx);
        app.update_text_recognition(ctx);
        completion.finish(Ok(pin::ImageText(vec![pin::TextLine {
            text: "visible hidden".into(),
            bounds: egui::Rect::from_min_max(egui::pos2(0.2, 0.2), egui::pos2(0.8, 0.4)),
            spans: vec![
                pin::TextSpan {
                    bytes: 0..7,
                    bounds: egui::Rect::from_min_max(egui::pos2(0.2, 0.2), egui::pos2(0.48, 0.4)),
                },
                pin::TextSpan {
                    bytes: 8..14,
                    bounds: egui::Rect::from_min_max(egui::pos2(0.52, 0.2), egui::pos2(0.8, 0.4)),
                },
            ],
        }])));
        app.update_text_recognition(ctx);
        app.handle_event(paste_event(None), ctx);
        app.update_text_recognition(ctx);
        app.show_pins(ctx);
    });
    assert!(matches!(jobs.try_recv(), Err(mpsc::TryRecvError::Empty)));
    let recognized = app.session.pins[&3]
        .content
        .bitmap()
        .recognition()
        .text()
        .cloned()
        .expect("the uncropped paste recovers the original recognition");
    assert_eq!(recognized.all_text(), "visible hidden");

    let before_mark = app.session.pins[&2].content.bitmap().pixels.clone();
    let mut edited = ctx.run_ui(Default::default(), |ui| {
        let ctx = ui.ctx();
        app.begin_editor(2, ctx);
        ui::editor::get(ctx, 2)
            .unwrap()
            .lock()
            .unwrap()
            .document
            .add(snip2pin::editor::Mark {
                tool: snip2pin::editor::Tool::Pen,
                points: vec![egui::pos2(1.0, 2.0), egui::pos2(3.0, 4.0)],
                style: snip2pin::editor::MarkStyle {
                    color: egui::Color32::RED,
                    ..Default::default()
                },
                text: String::new(),
                text_box: Default::default(),
                transform: Default::default(),
            });
        app.end_editor(EditExit::Apply, ctx);
        app.update_text_recognition(ctx);
        app.show_pins(ctx);
    });
    edited.textures_delta.clear();
    assert_ne!(app.session.pins[&2].content.bitmap().pixels, before_mark);
    assert!(matches!(jobs.try_recv(), Err(mpsc::TryRecvError::Empty)));

    let text_copied_from = |id| {
        let mut copied = None;
        ui::pin::copy_image_text(
            &ctx,
            id,
            app.session.pins[&id].content.bitmap(),
            None,
            &mut Default::default(),
            |text| {
                copied = Some(text);
                Ok::<_, std::convert::Infallible>(())
            },
        )
        .unwrap();
        copied
    };
    assert_eq!(text_copied_from(2).as_deref(), Some("visible"));
    assert_eq!(text_copied_from(3), Some(recognized.all_text()));
    let visible = app.session.pins[&2].content.bitmap().recognition();
    let visible = visible.text().unwrap();
    assert!(
        visible.hit(egui::pos2(0.8, 0.4)),
        "the crop projects the text to its visible position"
    );
    assert!(
        !visible.hit(egui::pos2(0.25, 0.4)),
        "coordinates no longer use the original width"
    );
    app.open_pin_menu(3, None, &ctx);
    let mut popup = ctx.run_ui(Default::default(), |ui| app.show_pin_menu(ui.ctx()));
    popup.textures_delta.clear();

    let retained_text = Arc::downgrade(&recognized);
    drop(recognized);
    let _ = ctx.run_logic(&Default::default(), |ctx| app.close_pin(3, ctx));
    assert!(retained_text.upgrade().is_some());
    let _ = ctx.run_logic(&Default::default(), |ctx| app.close_pin(2, ctx));
    assert!(retained_text.upgrade().is_none());
    assert!(
        popup.viewport_output[&pin_menu_id()]
            .viewport_ui_cb
            .is_some()
    );
}

fn annotate_pin(app: &mut Snip2Pin, ctx: &egui::Context) {
    let orientation = pin::Orientation {
        horizontal: true,
        vertical: true,
    };
    let mut setup = ctx.run_ui(Default::default(), |ui| {
        app.session.pins.get_mut(&1).unwrap().content.orientation = orientation;
        app.begin_editor(1, ui.ctx());
        {
            let shared = ui::editor::get(ui.ctx(), 1).unwrap();
            let mut session = shared.lock().unwrap();
            session.select_tool(snip2pin::editor::Tool::Rectangle);
            session.draw(egui::pos2(0.5, 1.5), Default::default());
            session.drag_to(ui.ctx(), egui::pos2(2.5, 4.5));
            session.finish_drag(true);
            session.document.crop(egui::Rect::from_min_max(
                egui::pos2(0.0, 1.0),
                egui::pos2(3.0, 5.0),
            ));
        }
        app.end_editor(EditExit::Apply, ui.ctx());
    });
    setup.textures_delta.clear();
}

#[test]
fn pasted_edited_pins_preserve_crop_orientation_and_independent_annotations() {
    use snip2pin::editor::Selection;
    for cut in [false, true] {
        let ctx = egui::Context::default();
        let mut app = tiny_pin_app(&ctx);
        annotate_pin(&mut app, &ctx);
        let orientation = app.session.pins[&1].content.orientation;
        let original_texture = app.session.pins[&1].content.bitmap().texture.id();
        let expected = orientation.image(app.session.pins[&1].content.bitmap().pixels.clone());
        let _ = ctx.run_logic(&Default::default(), |ctx| {
            app.handle_event(
                Event::Pin(PinAction::TransferImage { id: 1, cut }, Default::default()),
                ctx,
            );
            app.handle_event(paste_event(None), ctx);
        });
        assert_eq!(app.session.pins[&2].content.orientation, orientation);
        assert_eq!(
            orientation.image(app.session.pins[&2].content.bitmap().pixels.clone()),
            expected
        );
        if !cut {
            assert_eq!(
                app.session.pins[&2].content.bitmap().texture.id(),
                original_texture
            );
        }
        let copied = app.session.pins[&2].content.edits().unwrap().clone();
        let before = copied.lock().unwrap().document.revision().marks[0]
            .points
            .clone();
        assert_eq!(
            copied.lock().unwrap().document.revision().crop.min,
            egui::pos2(0.0, 1.0)
        );
        let mut edit = ctx.run_ui(Default::default(), |ui| {
            app.begin_editor(2, ui.ctx());
            {
                let mut session = copied.lock().unwrap();
                session.selected = Some(Selection::Mark(0));
                session.nudge(egui::vec2(1.0, 0.0));
            }
            app.end_editor(EditExit::Apply, ui.ctx());
            app.handle_event(paste_event(None), ui.ctx());
        });
        edit.textures_delta.clear();
        assert_ne!(
            copied.lock().unwrap().document.revision().marks[0].points,
            before
        );
        assert_eq!(
            app.session.pins[&3]
                .content
                .edits()
                .unwrap()
                .lock()
                .unwrap()
                .document
                .revision()
                .marks[0]
                .points,
            before
        );
        if !cut {
            assert_eq!(
                app.session.pins[&1].content.bitmap().texture.id(),
                original_texture
            );
            assert_ne!(
                app.session.pins[&2].content.bitmap().texture.id(),
                original_texture
            );
            assert_eq!(
                app.session.pins[&1]
                    .content
                    .edits()
                    .unwrap()
                    .lock()
                    .unwrap()
                    .document
                    .revision()
                    .marks[0]
                    .points,
                before
            );
        }
        let _ = ctx.run_logic(&Default::default(), |ctx| {
            app.handle_event(
                paste_event(Some(Arc::new(ColorImage::filled(
                    [3, 4],
                    egui::Color32::BLUE,
                )))),
                ctx,
            )
        });
        assert!(app.session.pins[&4].content.edits().is_none());
    }
}

#[test]
fn copy_and_cut_paste_at_observed_content_bounds_instead_of_initial_placement() {
    for zoom in [1.0, 1.25, 2.0] {
        for cut in [false, true] {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom);
            let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
            warmup.textures_delta.clear();
            let mut app = tiny_pin_app(&ctx);
            let source = egui::Rect::from_min_size(
                egui::Pos2::from(fixtures::display().position()) + egui::vec2(70.0, 40.0),
                egui::vec2(90.0, 50.0),
            );
            assert_ne!(app.session.pins[&1].window.initial, source / zoom);
            let mut input = egui::RawInput::default();
            input.viewports.insert(
                pin_id(1),
                egui::ViewportInfo {
                    inner_rect: Some(source / zoom),
                    native_pixels_per_point: Some(1.0),
                    ..Default::default()
                },
            );
            let _ = ctx.run_logic(&input, |ctx| {
                app.handle_event(
                    Event::Pin(PinAction::TransferImage { id: 1, cut }, Default::default()),
                    ctx,
                )
            });
            assert_eq!(app.session.pins.contains_key(&1), !cut);
            // A subsequent move must not change the copied geometry snapshot.
            input.viewports.get_mut(&pin_id(1)).unwrap().inner_rect =
                Some(source.translate(egui::vec2(100.0, 60.0)) / zoom);
            let _ = ctx.run_logic(&input, |_| {});
            let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
                app.handle_event(paste_event(None), ctx)
            });
            let expected = source.translate(if cut {
                egui::Vec2::ZERO
            } else {
                egui::vec2(16.0, 16.0)
            });
            assert_eq!(app.session.pins[&2].window.initial * zoom, expected);
            assert_eq!(
                app.session.pins[&2].content.bitmap().pixels.resolution(),
                [3, 5]
            );
        }
    }
}

#[test]
fn copy_cut_and_paste_keep_mirrored_source_pixels_and_release_the_old_pin() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let orientation = pin::Orientation {
        horizontal: true,
        vertical: true,
    };
    app.session.pins.get_mut(&1).unwrap().content.orientation = orientation;
    let expected = orientation.image(original.clone());
    let clipboard = |app: &mut Snip2Pin, event| {
        let input = egui::RawInput {
            events: vec![event],
            ..Default::default()
        };
        let focused = app.session.pins.contains_key(&1).then_some((1, false));
        let mut output = ctx.run_ui(input, |ui| {
            ui::pin::route_clipboard(ui, focused, None, &|action| {
                dispatch_pin(action, &app.sender, ui.ctx());
            });
        });
        output.textures_delta.clear();
        assert!(output.platform_output.commands.is_empty());
        ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(app, ctx, &mut eframe::Frame::_new_kittest());
        })
    };
    let copied = clipboard(&mut app, egui::Event::Copy);
    assert_demo_image(&ctx, &copied.platform_output, &expected);
    assert_eq!(
        app.session.pins[&1].content.bitmap().pixels.as_ref(),
        original.as_ref()
    );
    let cut = clipboard(&mut app, egui::Event::Cut);
    assert_demo_image(&ctx, &cut.platform_output, &expected);
    assert!(app.session.pins.is_empty());
    let pasted = clipboard(&mut app, egui::Event::Paste(String::new()));
    assert_eq!(app.session.pins.len(), 1);
    let pin = app.session.pins.values().next().unwrap();
    assert_eq!(pin.content.bitmap().pixels, expected);
    assert_eq!(pin.content.orientation, pin::Orientation::default());
    assert_eq!(
        pin.window.initial.size(),
        egui::Vec2::from(expected.resolution().map(|n| n as f32))
    );
    assert!(
        pasted.platform_output.commands.is_empty(),
        "paste cannot overwrite the clipboard"
    );
}

#[test]
fn text_from_a_child_viewport_releases_the_cut_pin_snapshot() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.session.launcher = crate::app::initialize_ui(&ctx, Preferences::default(), Locale::Chinese);
    let original = Arc::downgrade(&app.session.pins[&1].content.bitmap().pixels);
    annotate_pin(&mut app, &ctx);
    let cut = PinAction::TransferImage { id: 1, cut: true };
    app.handle_event(pin_event(cut, &ctx), &ctx);
    assert!(app.session.pins.is_empty());
    let pixels = BrowserSession::install(&ctx).image().unwrap();

    // Let the root go idle before a detached editor copies a color value.
    for _ in 0..4 {
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
    }
    assert!(original.upgrade().is_some());
    assert!(!ctx.has_requested_repaint_for(&ViewportId::ROOT));
    let mut child = egui::RawInput {
        viewport_id: ViewportId::from_hash_of("color-picker"),
        ..Default::default()
    };
    child.viewports.entry(child.viewport_id).or_default().parent = Some(ViewportId::ROOT);
    ctx.run_ui(child, |ui| ui.ctx().copy_text("#ff0000".into()))
        .textures_delta
        .clear();
    assert!(ctx.has_requested_repaint_for(&ViewportId::ROOT));

    let _ = ctx.run_logic(&Default::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(original.upgrade().is_none());

    // The same pixels can return from another app, without editable marks.
    app.handle_event(paste_event(Some(pixels.clone())), &ctx);
    let pasted = &app.session.pins[&2].content;
    assert_eq!(pasted.bitmap().pixels, pixels);
    assert_eq!(pasted.orientation, pin::Orientation::default());
    assert!(pasted.edits().is_none());
}

#[test]
fn failed_copy_keeps_the_last_successful_paste_location_for_the_same_image() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    let source = egui::Rect::from_min_size(
        egui::Pos2::from(fixtures::display().position()) + egui::vec2(70.0, 80.0),
        egui::vec2(30.0, 50.0),
    );
    let mut input = egui::RawInput::default();
    input.viewports.insert(
        pin_id(1),
        egui::ViewportInfo {
            inner_rect: Some(source),
            native_pixels_per_point: Some(1.0),
            ..Default::default()
        },
    );
    let _ = ctx.run_logic(&input, |ctx| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: false },
                Default::default(),
            ),
            ctx,
        )
    });
    input.viewports.get_mut(&pin_id(1)).unwrap().inner_rect =
        Some(source.translate(egui::vec2(160.0, 80.0)));
    app.clipboard = platform::clipboard::Clipboard::ImageWriter(|_| {
        Err(Text::ClipboardError.with("generated failure"))
    });
    let _ = ctx.run_logic(&input, |ctx| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: false },
                Default::default(),
            ),
            ctx,
        )
    });
    assert!(matches!(
        app.session.message,
        Some(Message::Text(Text::ClipboardError, _))
    ));

    app.clipboard = platform::clipboard::Clipboard::Demo;
    let _ = ctx.run_logic(&input, |ctx| app.handle_event(paste_event(None), ctx));
    assert_eq!(
        app.session.pins[&2].window.initial,
        source.translate(egui::vec2(16.0, 16.0))
    );
}

#[test]
fn locked_or_failed_cuts_preserve_the_original_and_do_not_access_the_clipboard() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    app.set_pin_locked(1, true, &ctx);
    app.clipboard =
        platform::clipboard::Clipboard::ImageWriter(|_| panic!("locked cut cannot write"));
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: true },
                Default::default(),
            ),
            ctx,
        );
    });
    assert!(app.session.pins[&1].locked());
    app.set_pin_locked(1, false, &ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    app.clipboard = platform::clipboard::Clipboard::ImageWriter(|_| {
        Err(Text::ClipboardError.with("generated failure"))
    });
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: true },
                Default::default(),
            ),
            ctx,
        );
    });
    assert!(Arc::ptr_eq(
        &app.session.pins[&1].content.bitmap().pixels,
        &original
    ));
    assert!(app.session.message.is_some());
    app.clipboard = platform::clipboard::Clipboard::ImageWriter(|_| Ok(()));
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: false },
                Default::default(),
            ),
            ctx,
        );
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: true },
                Default::default(),
            ),
            ctx,
        );
    });
    assert!(app.session.pins.is_empty());
    assert!(app.session.message.is_none());
    assert!(output.platform_output.commands.is_empty());
}

#[test]
fn only_the_latest_paste_requests_activation_when_pins_draw_out_of_order() {
    let ctx = egui::Context::default();
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    let mut app = app();
    let image = Arc::new(ColorImage::filled([4, 6], egui::Color32::BLUE));
    for _ in 0..3 {
        app.handle_event(paste_event(Some(image.clone())), &ctx);
    }
    let repaints = Arc::new(Mutex::new(Vec::new()));
    let observed = repaints.clone();
    ctx.set_request_repaint_callback(move |info| {
        observed.lock().unwrap().push(info.viewport_id);
    });

    for id in [2, 3, 1] {
        acknowledge_pin_frame(&mut app, &ctx, id);
    }
    let repaints = repaints.lock().unwrap();
    assert!(repaints.contains(&pin_id(3)));
    assert!(!repaints.contains(&pin_id(1)) && !repaints.contains(&pin_id(2)));
    assert!(BrowserSession::install(&ctx).image().is_none());
}

#[test]
fn paste_image_needs_no_capture_permission_and_stays_in_memory() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.permission = ScreenPermission::Required;
    let image = Arc::new(ColorImage::filled([1, 100], egui::Color32::BLUE));
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.handle_event(paste_event(Some(image.clone())), ctx)
    });
    assert_eq!(
        app.session.pins[&1].content.bitmap().pixels.as_ref(),
        image.as_ref()
    );
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.capture_worker.is_none());
    assert!(output.platform_output.commands.is_empty());

    app.home_visible = false;
    let limit = ctx.input(|input| input.max_texture_side);
    let oversized = Arc::new(ColorImage::filled([limit + 1, 1], egui::Color32::WHITE));
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.handle_event(paste_event(Some(oversized)), ctx)
    });
    assert_eq!(app.session.pins.len(), 1);
    assert_eq!(
        app.session.pins[&1].content.bitmap().pixels.as_ref(),
        image.as_ref()
    );
    assert!(app.home_visible);
    assert!(
        app.session
            .message
            .as_ref()
            .unwrap()
            .render(Locale::Chinese)
            .contains(&format!("{limit} 像素"))
    );
    assert!(output.platform_output.commands.is_empty());

    app.session.launcher.recording.toggle(&ctx);
    app.handle_event(paste_event(Some(image.clone())), &ctx);
    assert_eq!(
        app.session.pins.len(),
        1,
        "recording must suppress queued paste input"
    );
    app.session.launcher.recording.cancel();
    app.session.launcher.recording.sync_input(&ctx);
    app.start_capture_request();
    app.handle_event(paste_event(Some(image)), &ctx);
    assert_eq!(
        app.session.pins.len(),
        1,
        "capture must suppress queued paste input"
    );
}
