use super::*;
use idea2crate_virtual_desktop::BrowserSession;
use snip2pin::{
    geometry,
    i18n::{self, Language},
};

#[path = "desktop_clipboard.rs"]
mod clipboard;
#[path = "desktop_editor.rs"]
mod editor;
#[path = "pin_pipeline.rs"]
mod pin_pipeline;

#[cfg(target_os = "macos")]
#[path = "macos_drag.rs"]
mod macos_drag;

#[cfg(target_os = "windows")]
#[path = "../../platform/windows/pointer_test.rs"]
mod windows_pointer;

#[cfg(target_os = "macos")]
#[path = "../../platform/desktop/work_area.rs"]
mod work_area;

fn app() -> Snip2Pin {
    let (sender, events) = mpsc::channel();
    let launcher = launcher::State::new(
        Preferences::default(),
        Locale::Chinese,
        egui::os::OperatingSystem::from_target_os(),
    );
    let session = AppSession::new(launcher, None);
    Snip2Pin {
        services: Default::default(),
        session,
        clipboard: platform::clipboard::Clipboard::Demo,
        sender,
        events,
        phase: Phase::Idle,
        next_capture_id: 0,
        capture_worker: None,
        display_generation: Arc::new(AtomicU64::new(0)),
        applied_display_generation: 0,
        layers: BTreeMap::new(),
        active_display: None,
        pin_menu: None,
        layer_presentation: None,
        quit_confirmation: None,
        next_quit_request: 0,
        pending_paste_focus: None,
        shortcut: None,
        icon_data: None,
        config_path: None,
        suppress_shortcut_until: Instant::now(),
        test_fixtures: true,
        tray: None,
        startup: None,
        startup_enabled: false,
        exiting: false,
        home_visible: true,
        booting: false,
        permission: ScreenPermission::default(),
        relaunch: Arc::new(Mutex::new(None)),
    }
}

#[cfg(target_os = "windows")]
fn prepare_capture_layers(app: &mut Snip2Pin, ctx: &egui::Context) {
    for visible in [false, true] {
        let mut root = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::logic(app, ui.ctx(), &mut frame);
            eframe::App::ui(app, ui, &mut frame);
        });
        root.textures_delta.clear();
        for (&display, layer) in &app.layers {
            let viewport = &root.viewport_output[&layer_id(display)];
            assert_eq!(viewport.builder.visible, Some(visible));
            assert_eq!(viewport.builder.mouse_passthrough, Some(true));
            let bounds =
                egui::Rect::from_min_size(egui::Pos2::ZERO, layer.display.logical_size().into());
            let mut input = egui::RawInput {
                viewport_id: layer_id(display),
                screen_rect: Some(bounds),
                ..Default::default()
            };
            input.viewports.insert(
                layer_id(display),
                egui::ViewportInfo {
                    inner_rect: Some(bounds),
                    native_pixels_per_point: Some(layer.display.scale),
                    ..Default::default()
                },
            );
            let mut output = ctx.run_ui(input, |ui| {
                viewport
                    .viewport_ui_cb
                    .as_ref()
                    .expect("production capture callback")(ui)
            });
            output.textures_delta.clear();
        }
    }
    let mut root = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::logic(app, ui.ctx(), &mut frame);
        eframe::App::ui(app, ui, &mut frame);
    });
    root.textures_delta.clear();
    for &display in app.layers.keys() {
        assert_eq!(
            root.viewport_output[&layer_id(display)]
                .builder
                .mouse_passthrough,
            Some(false)
        );
    }
}

#[cfg(target_os = "windows")]
fn render_retained_layer(
    mut input: egui::RawInput,
    initial_size: egui::Vec2,
) -> mpsc::Receiver<egui::FullOutput> {
    let (frames, output) = mpsc::channel();
    input.viewport_id = layer_id(0);
    input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, initial_size));
    egui::Context::set_immediate_viewport_renderer(move |ctx, viewport| {
        assert_eq!(viewport.ids.this, input.viewport_id);
        // Glow applies this builder's resize/show commands after the immediate paint.
        let mut frame = ctx.run_ui(input.clone(), viewport.viewport_ui_cb);
        frame.textures_delta.clear();
        frames.send(frame).unwrap();
    });
    output
}

#[cfg(target_os = "windows")]
fn paint_mapped_layer(
    ctx: &egui::Context,
    mut input: egui::RawInput,
    viewport: &egui::ViewportOutput,
) -> egui::FullOutput {
    input.viewport_id = layer_id(0);
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        viewport.builder.inner_size.unwrap(),
    ));
    let mut frame = ctx.run_ui(input, |ui| viewport.viewport_ui_cb.as_ref().unwrap()(ui));
    frame.textures_delta.clear();
    frame
}

#[cfg(target_os = "windows")]
#[test]
fn retained_capture_prepares_without_a_hidden_redraw_but_waits_for_the_mapped_paint() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let mut input = egui::RawInput::default();
    input.viewports.insert(layer_id(0), Default::default());
    let request = app.start_capture_request();
    app.accept_capture(request, Ok(vec![fixtures::snapshot()]), None, &ctx);
    let size = app.layers[&0].display.logical_size().into();
    let frames = render_retained_layer(input.clone(), size);
    // Only the root receives frames while the HWND is hidden.
    ctx.run_ui(input.clone(), |ui| app.show_layers(ui.ctx()))
        .textures_delta
        .clear();
    assert!(!frames.try_recv().unwrap().shapes.is_empty());
    app.handle_event(app.events.try_recv().unwrap(), &ctx);
    let mut mapped = ctx.run_ui(input.clone(), |ui| app.show_layers(ui.ctx()));
    mapped.textures_delta.clear();
    let layer = &mapped.viewport_output[&layer_id(0)];
    assert_eq!(layer.builder.visible, Some(true));
    assert_eq!(layer.builder.mouse_passthrough, Some(true));
    assert!(
        app.events.try_recv().is_err(),
        "hidden frame reported visible"
    );
    let painted = paint_mapped_layer(&ctx, input.clone(), layer);
    assert!(!painted.shapes.is_empty());
    app.handle_event(app.events.try_recv().unwrap(), &ctx);
    let mut ready = ctx.run_ui(input, |ui| app.show_layers(ui.ctx()));
    ready.textures_delta.clear();
    let layer = &ready.viewport_output[&layer_id(0)];
    assert_eq!(layer.builder.visible, Some(true));
    assert_eq!(layer.builder.mouse_passthrough, Some(false));
    assert!(
        layer.viewport_ui_cb.is_some(),
        "selection repaints independently"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn capture_paints_hidden_then_mapped_before_accepting_input() {
    // Windows can update the DPI while hidden or on show, then restore stale bounds.
    for hidden_dpi in [1.5, 2.0] {
        check_capture_handoff(hidden_dpi);
    }
}

#[cfg(target_os = "windows")]
fn check_capture_handoff(hidden_dpi: f32) {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let mut snapshot = fixtures::snapshot();
    snapshot.display.scale = 1.5;
    snapshot.display.origin = [0.0, 0.0];
    snapshot.display.size = [2560.0, 1600.0];
    let request = app.start_capture_request();
    app.accept_capture(request, Ok(vec![snapshot]), None, &ctx);
    let publish = |app: &Snip2Pin| {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
        output.textures_delta.clear();
        output
    };
    let screen = egui::vec2(2560.0, 1600.0);
    let stale = egui::vec2(2582.0, 1622.0);
    for (visible, dpi, pixels) in [
        (false, 2.0, stale),
        (false, hidden_dpi, screen),
        (true, 1.5, stale),
        (true, 1.5, screen),
    ] {
        app.test_fixtures = pixels == screen;
        let output = publish(&app);
        let viewport = &output.viewport_output[&layer_id(0)];
        assert_eq!(viewport.builder.visible, Some(visible));
        assert_eq!(viewport.builder.mouse_passthrough, Some(true));
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, pixels / dpi);
        let mut input = egui::RawInput {
            viewport_id: layer_id(0),
            screen_rect: Some(bounds),
            events: vec![
                egui::Event::PointerMoved(bounds.center()),
                egui::Event::PointerButton {
                    pos: bounds.center(),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: bounds.center(),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        input.viewports.insert(
            layer_id(0),
            egui::ViewportInfo {
                native_pixels_per_point: Some(dpi),
                inner_rect: Some(bounds),
                ..Default::default()
            },
        );
        let mut frame = ctx.run_ui(input, |ui| viewport.viewport_ui_cb.as_ref().unwrap()(ui));
        frame.textures_delta.clear();
        if pixels == stale {
            let commands = &frame.viewport_output[&layer_id(0)].commands;
            assert!(commands.contains(&ViewportCommand::InnerSize(screen / dpi)));
            assert!(commands.contains(&ViewportCommand::OuterPosition(egui::Pos2::ZERO)));
            assert!(app.events.try_recv().is_err(), "stale frame reported ready");
            continue;
        }
        assert!(
            frame
                .shapes
                .iter()
                .any(|shape| matches!(shape.shape, egui::Shape::Mesh(_)))
        );
        assert!(
            frame
                .viewport_output
                .values()
                .flat_map(|viewport| &viewport.commands)
                .all(|command| !matches!(command, ViewportCommand::Focus))
        );
        let events = app.events.try_iter().collect::<Vec<_>>();
        assert_eq!(events.len(), 1);
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::Selection { .. }))
        );
        for event in events {
            app.handle_event(event, &ctx);
        }
    }
    let output = publish(&app);
    assert_eq!(
        output.viewport_output[&layer_id(0)]
            .builder
            .mouse_passthrough,
        Some(false)
    );
    assert!(app.layer_presentation.as_ref().unwrap().until.is_none());
    app.reset_capture(&ctx);
    assert!(app.layer_presentation.is_none());
}

#[test]
fn escape_cancels_before_capture_layer_preparation() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let request = app.start_capture_request();
    app.accept_capture(request, Ok(vec![fixtures::snapshot()]), None, &ctx);
    let viewport = app.layers[&0].viewport_id();
    let mut root = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    root.textures_delta.clear();
    let mut input = egui::RawInput {
        viewport_id: viewport,
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    input
        .viewports
        .insert(viewport, egui::ViewportInfo::default());
    let mut frame = ctx.run_ui(input, |ui| {
        root.viewport_output[&viewport]
            .viewport_ui_cb
            .as_ref()
            .unwrap()(ui);
    });
    frame.textures_delta.clear();
    assert!(frame.shapes.is_empty());
    let events = app.events.try_iter().collect::<Vec<_>>();
    assert!(
        matches!(events.as_slice(), [Event::Selection {
        request_id, action: overlay::Action::Cancel, ..
    }] if *request_id == request),
        "Escape must cancel instead of acknowledging a preparation frame"
    );
    for event in events {
        app.handle_event(event, &ctx);
    }
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.layer_presentation.is_none());
    assert!(app.layers.values().all(|layer| layer.selection.is_none()));
}

#[test]
fn help_menu_requests_the_user_guide_without_showing_home_or_capturing() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.home_visible = false;
    for (language, locale) in [
        (Language::Chinese, Locale::Chinese),
        (Language::English, Locale::English),
    ] {
        app.session.launcher.preferences.language = language;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.handle_event(Event::Tray(tray::Action::Help), ui.ctx());
        });
        output.textures_delta.clear();
        assert!(!app.home_visible);
        assert!(matches!(app.phase, Phase::Idle));
        assert!(
            output
                .platform_output
                .commands
                .iter()
                .any(|command| matches!(
                    command,
                    egui::OutputCommand::OpenUrl(url) if url.url == locale.help_url()
                ))
        );
    }
}

#[test]
fn language_changes_preserve_pins_preferences_and_existing_messages() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let directory = tempfile::tempdir().expect("isolated settings");
    app.config_path = Some(directory.path().join("preferences.toml"));
    app.session.launcher.preferences.theme = settings::Theme::Dark;
    app.session.launcher.preferences.icon = settings::Icon::Metal;
    let original = app.session.launcher.preferences;
    let pixels = app.session.pins[&1].content.bitmap().pixels.clone();
    let initial = app.session.pins[&1].window.initial;
    let message = Text::ShortcutError.context(Text::ShortcutModifiers.into());
    app.session.message = Some(message.clone());
    for (language, locale) in [
        (Language::English, Locale::English),
        (Language::Chinese, Locale::Chinese),
        (Language::System, Locale::Chinese),
    ] {
        app.change_view_preferences(
            Preferences {
                language,
                ..app.session.launcher.preferences
            },
            &ctx,
        );
        assert_eq!(i18n::locale(&ctx), locale);
        assert_eq!(
            app.session.launcher.preferences,
            Preferences {
                language,
                ..original
            }
        );
        assert_eq!(
            Preferences::load(app.config_path.as_ref().expect("path")).expect("saved"),
            app.session.launcher.preferences
        );
        assert!(Arc::ptr_eq(
            &pixels,
            &app.session.pins[&1].content.bitmap().pixels
        ));
        assert_eq!(app.session.pins[&1].window.initial, initial);
        assert_eq!(app.session.message.as_ref(), Some(&message));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
        output.textures_delta.clear();
        assert!(
            !output
                .viewport_output
                .values()
                .flat_map(|viewport| &viewport.commands)
                .any(|command| matches!(
                    command,
                    ViewportCommand::OuterPosition(_) | ViewportCommand::InnerSize(_)
                ))
        );
    }
}

#[test]
fn pending_capture_can_be_cancelled_before_the_backend_returns() {
    let ctx = egui::Context::default();
    let mut app = app();
    let id = app.start_capture_request();
    let mut output = ctx.run_ui(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ui| {
            eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
        },
    );
    output.textures_delta.clear();
    assert!(matches!(app.phase, Phase::Idle));
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    assert!(
        matches!(app.phase, Phase::Idle),
        "a late backend result cannot restart a cancelled selection"
    );
    let current = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    assert!(matches!(app.phase, Phase::Reading(id) if id == current));

    app.accept_capture(current, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.accept_capture(
        current,
        Err("generated duplicate failure".into()),
        None,
        &ctx,
    );
    assert!(matches!(app.phase, Phase::Selecting(selection) if selection.id == current));
}

#[test]
fn capture_failure_is_visible_even_if_home_was_closed() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.home_visible = false;
    let id = app.start_capture_request();
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.accept_capture(id, Err("generated backend failure".into()), None, ctx);
    });
    assert_eq!(
        app.session
            .message
            .as_ref()
            .map(|message| message.render(Locale::English))
            .as_deref(),
        Some("generated backend failure")
    );
    assert!(app.home_visible);
    assert!(matches!(app.phase, Phase::Idle));
    assert!(output.viewport_commands[&ViewportId::ROOT].contains(&ViewportCommand::Visible(true)));
}

#[test]
#[ignore = "generated 4K handoff benchmark; run explicitly in debug and release"]
fn capture_handoff_generated_4k_benchmark() {
    let mut timings = Vec::new();
    for _ in 0..3 {
        let ctx = egui::Context::default();
        ctx.input_mut(|input| input.max_texture_side = 8192);
        let mut app = app();
        let snapshots = (0..2)
            .map(|id| Snapshot {
                windows: Arc::from([]),
                display: Display {
                    id,
                    origin: [id as f32 * 3840.0, 0.0],
                    size: [3840.0, 2160.0],
                    scale: 1.0,
                },
                pixels: Arc::new(ColorImage::filled(
                    [3840, 2160],
                    egui::Color32::from_rgb(50, 100, 150),
                )),
            })
            .collect();
        let id = app.start_capture_request();
        let started = Instant::now();
        app.accept_capture(id, Ok(snapshots), None, &ctx);
        timings.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    eprintln!("generated 2x4K capture handoff, UI-thread milliseconds: {timings:?}");
}

#[test]
fn oversized_capture_shows_an_error_without_uploading_or_crashing() {
    let ctx = egui::Context::default();
    ctx.input_mut(|input| input.max_texture_side = 128);
    let mut app = app();
    let id = app.start_capture_request();
    let mut snapshot = fixtures::snapshot();
    snapshot.pixels = Arc::new(ColorImage::filled([129, 1], egui::Color32::BLACK));
    app.accept_capture(id, Ok(vec![snapshot]), None, &ctx);
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.layers.is_empty());
    assert!(
        app.session
            .message
            .as_ref()
            .is_some_and(|message| message.render(Locale::English).contains("128"))
    );
    assert!(app.home_visible);
}

#[test]
fn initial_display_fit_keeps_original_capture_pixels_for_copy() {
    let ctx = egui::Context::default();
    let mut app = app();
    let snapshot = fixtures::snapshot();
    let original = snapshot.pixels.clone();
    let display_size = snapshot.display.logical_size();
    let rect = geometry::PixelRect {
        x: 0,
        y: 0,
        width: original.resolution()[0] as u32,
        height: original.resolution()[1] as u32,
    };
    let session = app.start_capture_request();
    app.accept_capture(session, Ok(vec![snapshot]), None, &ctx);
    let mut setup = ctx.run_ui(egui::RawInput::default(), |_| {});
    setup.textures_delta.clear();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.selection_action(session, 0, overlay::Action::Select(rect), ui.ctx());
    });
    let uploaded_full_size = output
        .textures_delta
        .set
        .values()
        .flatten()
        .any(|delta| delta.image.resolution() == original.resolution());
    output.textures_delta.clear();
    assert!(
        !uploaded_full_size,
        "the full-screen pin should keep the selection texture"
    );
    let pin = &app.session.pins[&1];
    assert!(pin.window.initial.width() <= display_size[0]);
    let work_area = pin.window.work_areas[pin.window.fallback_area]
        / (DESKTOP_UNITS.per_point(pin.window.display_scale) * ctx.zoom_factor());
    assert!(work_area.contains_rect(pin.window.initial));
    assert_eq!(pin.content.bitmap().pixels.as_ref(), original.as_ref());
    assert!(output.platform_output.commands.is_empty());
    let output = acknowledge_pin_frame(&mut app, &ctx, 1);
    assert_demo_image(&ctx, &output.platform_output, &original);
}

#[test]
fn missing_permission_keeps_capture_idle_and_opens_an_actionable_home() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.test_fixtures = false;
    app.home_visible = false;
    let mut prompts = 0;
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        assert!(!app.check_capture_permission(
            ctx,
            || false,
            || {
                prompts += 1;
                false
            }
        ));
        assert!(!app.check_capture_permission(ctx, || false, || panic!("no repeated prompt")));
    });
    assert_eq!(prompts, 1);
    assert!(matches!(app.phase, Phase::Idle));
    assert_eq!(app.permission, ScreenPermission::Required);
    assert!(app.home_visible);
    assert!(app.layers.is_empty());
    assert!(app.session.pins.is_empty());
    assert!(output.viewport_commands[&ViewportId::ROOT].contains(&ViewportCommand::Visible(true)));
    assert!(app.check_capture_permission(&ctx, || true, || panic!("already granted")));
    assert_eq!(app.permission, ScreenPermission::Granted);
}

fn assert_idle_layer(output: &egui::FullOutput, id: ViewportId) {
    let layer = output.viewport_output.get(&id);
    assert_eq!(layer.is_none(), cfg!(target_os = "linux"));
    if let Some(layer) = layer {
        assert_eq!(layer.builder.transparent, Some(true));
        assert_eq!(layer.builder.mouse_passthrough, Some(true));
        assert_eq!(layer.builder.active, Some(false));
        assert_ne!(layer.builder.fullscreen, Some(true));
        assert!(!layer.commands.contains(&ViewportCommand::Focus));
    }
}

#[test]
fn background_bootstrap_keeps_capture_layers_available_without_painting_home() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    app.home_visible = false;
    app.booting = true;
    let display = fixtures::display();
    let display_id = display.id;
    app.layers.insert(display_id, Layer::idle(display, 0));
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.show_layers(ui.ctx());
        assert!(!app.prepare_home(ui.ctx()));
    });
    output.textures_delta.clear();
    assert!(
        output.shapes.is_empty(),
        "background startup has no visible home contents"
    );
    assert!(!app.booting);
    assert!(
        matches!(app.phase, Phase::Idle),
        "startup never captures the desktop"
    );
    assert!(
        output.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::Visible(false))
    );
    assert_idle_layer(&output, layer_id(display_id));

    // Reissuing a visibility command schedules yet another root repaint.
    let mut idle = ctx.run_ui(egui::RawInput::default(), |ui| {
        assert!(!app.prepare_home(ui.ctx()));
    });
    idle.textures_delta.clear();
    assert!(
        !idle.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::Visible(false))
    );
}

#[test]
fn tray_home_and_quit_dispatch_root_commands() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.home_visible = false;
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::Home, ctx)
    });
    assert!(app.home_visible);
    assert!(output.viewport_commands[&ViewportId::ROOT].contains(&ViewportCommand::Visible(true)));
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::Quit, ctx)
    });
    assert!(app.exiting);
    assert!(output.viewport_commands[&ViewportId::ROOT].contains(&ViewportCommand::Close));
}

#[test]
fn opening_home_restores_a_minimized_window_before_requesting_focus() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.home_visible = false;
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::Home, ctx);
    });
    let commands = &output.viewport_commands[&ViewportId::ROOT];
    let prepared = commands
        .iter()
        .position(|command| *command == ViewportCommand::Decorations(true))
        .expect("prepare Home before showing it");
    let shown = commands
        .iter()
        .position(|command| *command == ViewportCommand::Visible(true))
        .expect("show Home");
    assert!(prepared < shown);
    let restored = commands
        .iter()
        .position(|command| *command == ViewportCommand::Minimized(false))
        .expect("opening Home must restore it from the Dock");
    let focus = commands
        .iter()
        .position(|command| *command == ViewportCommand::Focus)
        .expect("opening Home must request keyboard focus");
    assert!(restored < focus);
}

#[test]
fn opening_home_without_a_confirmation_restores_normal_window_level() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::Home, ctx)
    });
    let commands = &output.viewport_commands[&ViewportId::ROOT];
    assert!(commands.contains(&ViewportCommand::WindowLevel(egui::WindowLevel::Normal)));
    assert!(!commands.contains(&ViewportCommand::WindowLevel(
        egui::WindowLevel::AlwaysOnTop
    )));
}

#[test]
fn capture_never_switches_the_desktop_into_native_fullscreen() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let id = app.start_capture_request();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, ui.ctx());
        app.show_layers(ui.ctx());
        app.reset_capture(ui.ctx());
    });
    output.textures_delta.clear();
    assert!(
        output.viewport_output.values().all(|viewport| {
            viewport.builder.fullscreen != Some(true)
                && viewport.builder.monitor.is_none()
                && !viewport.commands.iter().any(|command| {
                    matches!(
                        command,
                        ViewportCommand::Fullscreen(_) | ViewportCommand::SetMonitor(_)
                    )
                })
        }),
        "capture must never enter/leave native fullscreen or switch monitors"
    );
    assert_eq!(
        output.viewport_output[&layer_id(0)].builder.window_type,
        Some(egui::X11WindowType::Dock),
        "X11 capture layers must cover panels without work-area constraints or native fullscreen"
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn screen_layers_are_visible_only_for_capture_or_recovery_notice() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let visible = |app: &Snip2Pin| {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
        output.textures_delta.clear();
        output
            .viewport_output
            .get(&layer_id(0))
            .is_some_and(|v| v.builder.visible != Some(false))
    };
    assert!(!visible(&app), "an idle layer must not occupy the desktop");
    let request = app.start_capture_request();
    app.accept_capture(request, Ok(vec![fixtures::snapshot()]), None, &ctx);
    assert_eq!(
        visible(&app),
        !cfg!(target_os = "windows"),
        "Windows capture must paint before mapping its layer"
    );
    app.reset_capture(&ctx);
    assert!(!visible(&app), "cancellation must unmap the layer");
    app.toggle_pin_lock(1, &ctx);
    app.show_unlock_hint(1, None, &ctx);
    assert!(
        !visible(&app),
        "prepare a notice before revealing its layer"
    );
    app.handle_event(
        Event::Layer(
            app.layer_presentation.as_ref().unwrap().raised.clone(),
            LayerReport::Measured(0, test_hint_bounds()),
        ),
        &ctx,
    );
    assert!(visible(&app), "a recovery notice must remain visible");
    app.clear_layer_presentation(&ctx);
    assert!(!visible(&app), "expired notices must release the desktop");
}

#[test]
fn selection_layer_positions_once_and_waits_for_pointer_entry_on_x11() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    let viewport = layer_id(0);
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    setup.textures_delta.clear();
    let callback = setup.viewport_output[&viewport]
        .viewport_ui_cb
        .as_ref()
        .expect("selection callback");
    for index in 0..3 {
        let mut input = egui::RawInput {
            viewport_id: viewport,
            focused: index == 2,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(680.0, 420.0),
            )),
            ..Default::default()
        };
        if index == 1 {
            input
                .events
                .push(egui::Event::PointerMoved(egui::pos2(40.0, 40.0)));
        }
        input.viewports.insert(
            viewport,
            egui::ViewportInfo {
                outer_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(84.0, 104.0),
                    egui::vec2(680.0, 420.0),
                )),
                ..Default::default()
            },
        );
        let mut output = ctx.run_ui(input, |ui| callback(ui));
        output.textures_delta.clear();
        let count = output.viewport_output[&viewport]
            .commands
            .iter()
            .filter(|command| matches!(command, ViewportCommand::OuterPosition(_)))
            .count();
        assert_eq!(count, usize::from(index == 0));
        #[cfg(target_os = "linux")]
        assert_eq!(
            output.platform_output.cursor_icon == egui::CursorIcon::Crosshair,
            index == 2,
            "the crosshair means Esc will reach the selection"
        );
        #[cfg(target_os = "linux")]
        assert_eq!(
            output.viewport_output[&viewport]
                .commands
                .contains(&ViewportCommand::Focus),
            index == 1,
            "focus once after the layer receives pointer input"
        );
    }
}

#[test]
fn capture_initially_highlights_the_display_under_the_cursor() {
    let ctx = egui::Context::default();
    let mut app = app();
    let mut left = fixtures::snapshot();
    left.display.id = 9;
    left.display.origin = [-680.0, -100.0];
    left.display.scale = 2.0;
    let id = app.start_capture_request();
    app.accept_capture(
        id,
        Ok(vec![fixtures::snapshot(), left]),
        Some([-300.0, -50.0]),
        &ctx,
    );
    assert_eq!(
        app.active_display,
        Some(9),
        "the pointer chooses the screen, not display ordering or the launcher"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn display_resize_during_selection_cannot_block_escape_or_keep_intercepting_input() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.test_fixtures = false;
    let mut root = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    root.textures_delta.clear();
    let viewport = layer_id(0);
    let callback = root.viewport_output[&viewport]
        .viewport_ui_cb
        .as_ref()
        .unwrap();
    let mut input = egui::RawInput {
        viewport_id: viewport,
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1440.0, 900.0),
        )),
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: Some(egui::Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    input
        .viewports
        .insert(viewport, egui::ViewportInfo::default());
    let mut output = ctx.run_ui(input, |ui| callback(ui));
    output.textures_delta.clear();
    // Deliver child events as the root does, without invoking native focus or cursor APIs.
    app.test_fixtures = true;
    while let Ok(event) = app.events.try_recv() {
        app.handle_event(event, &ctx);
    }
    assert!(
        matches!(app.phase, Phase::Idle),
        "changed display dimensions must not trap Escape behind the size guard"
    );
    let mut root = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    root.textures_delta.clear();
    assert_eq!(
        root.viewport_output[&viewport].builder.mouse_passthrough,
        Some(true),
        "cancelled layers must release desktop input"
    );
    assert!(app.session.pins.is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn reconnected_display_refreshes_reused_layer_before_accepting_pointer_input() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let viewport = layer_id(9);
    // AppKit can move a prepared layer onto the remaining screen while its
    // display is unplugged. Reconnecting with the same layout leaves the
    // framework's cached builder unchanged, even though the native frame moved.
    for _ in 0..2 {
        app.test_fixtures = false;
        let mut external = fixtures::snapshot();
        external.display.id = 9;
        external.display.origin = [-680.0, 0.0];
        let display = external.display.clone();
        let id = app.start_capture_request();
        app.accept_capture(id, Ok(vec![fixtures::snapshot(), external]), None, &ctx);
        let mut root = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
        root.textures_delta.clear();
        let callback = root.viewport_output[&viewport]
            .viewport_ui_cb
            .as_ref()
            .expect("production selection callback");
        let stale_bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(stale_bounds),
            events: vec![egui::Event::PointerMoved(egui::pos2(40.0, 40.0))],
            ..Default::default()
        };
        input
            .viewports
            .insert(viewport, egui::ViewportInfo::default());
        let mut output = ctx.run_ui(input, |ui| callback(ui));
        output.textures_delta.clear();
        let commands = &output.viewport_output[&viewport].commands;
        assert!(
            commands.iter().any(|command| matches!(
                command,
                ViewportCommand::OuterPosition(position)
                    if *position == egui::Pos2::from(display.position())
            )),
            "reused capture layer must return to its source display"
        );
        assert!(
            commands.iter().any(|command| matches!(
                command,
                ViewportCommand::InnerSize(size)
                    if *size == egui::Vec2::from(display.logical_size())
            )),
            "stale native size must be refreshed before the size guard"
        );
        assert!(
            app.events.try_recv().is_err(),
            "stale input must be ignored"
        );
        // A second stale frame cannot retry placement or consume input.
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(stale_bounds),
            ..Default::default()
        };
        input
            .viewports
            .insert(viewport, egui::ViewportInfo::default());
        let mut output = ctx.run_ui(input, |ui| callback(ui));
        output.textures_delta.clear();
        assert!(
            !output.viewport_output[&viewport]
                .commands
                .iter()
                .any(|command| {
                    matches!(
                        command,
                        ViewportCommand::OuterPosition(_) | ViewportCommand::InnerSize(_)
                    )
                })
        );
        // Deliver the actual post-resize bounds, then move and click on the
        // external screen through the production callback and event dispatcher.
        app.test_fixtures = true;
        for pressed in [None, Some(true), Some(false)] {
            let mut root = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
            root.textures_delta.clear();
            let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, display.logical_size().into());
            let point = egui::pos2(40.0, 40.0);
            let mut events = vec![egui::Event::PointerMoved(point)];
            if let Some(pressed) = pressed {
                events.push(egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                viewport,
                egui::ViewportInfo {
                    inner_rect: Some(bounds),
                    focused: Some(true),
                    ..Default::default()
                },
            );
            let mut output = ctx.run_ui(input, |ui| {
                root.viewport_output[&viewport]
                    .viewport_ui_cb
                    .as_ref()
                    .unwrap()(ui);
                while let Ok(event) = app.events.try_recv() {
                    app.handle_event(event, ui.ctx());
                }
            });
            output.textures_delta.clear();
            assert_eq!(
                app.active_display,
                Some(9),
                "hover must activate the external display"
            );
        }
        let pin = app
            .session
            .pins
            .values()
            .next_back()
            .expect("external screen captured");
        assert_eq!(
            pin.content.bitmap().pixels.resolution(),
            fixtures::snapshot().pixels.resolution()
        );
        assert_eq!(pin.window.initial.min, egui::Pos2::from(display.position()));
        app.reset_capture(&ctx);
    }
}

#[test]
fn display_changes_cancel_capturing_and_selecting_without_losing_existing_pins() {
    for selecting in [false, true] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = app();
        let mut fixture = ctx.run_ui(egui::RawInput::default(), |ui| {
            let id = app.start_capture_request();
            app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, ui.ctx());
            app.selection_action(
                id,
                0,
                overlay::Action::Select(geometry::PixelRect {
                    x: 0,
                    y: 0,
                    width: 100,
                    height: 100,
                }),
                ui.ctx(),
            );
            app.session.pins[&1]
                .window
                .first_frame_drawn
                .store(true, Ordering::Release);
            app.reset_capture(ui.ctx());
            app.set_pin_locked(1, true, ui.ctx());
        });
        fixture.textures_delta.clear();
        let preserved = app.session.pins[&1].content.bitmap().pixels.clone();
        let mut snapshot = fixtures::snapshot();
        snapshot.display.id = 9;
        snapshot.display.origin = [-680.0, 0.0];
        let pixels = Arc::downgrade(&snapshot.pixels);
        let id = app.start_capture_request();
        if selecting {
            app.accept_capture(id, Ok(vec![snapshot]), None, &ctx);
        } else {
            app.layers
                .insert(9, Layer::idle(snapshot.display.clone(), 0));
            app.sender.send(Event::DisplaysChanged).unwrap();
            app.sender
                .send(Event::Ready {
                    request_id: id,
                    result: Ok(vec![snapshot]),
                    pointer: None,
                })
                .unwrap();
        }
        let mut old = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
        old.textures_delta.clear();
        if selecting {
            // The notification may be queued after an old selection action,
            // although it already invalidated the native display generation.
            app.sender
                .send(Event::Selection {
                    request_id: id,
                    display_id: 9,
                    action: overlay::Action::Select(geometry::PixelRect {
                        x: 0,
                        y: 0,
                        width: 20,
                        height: 20,
                    }),
                })
                .unwrap();
            app.sender.send(Event::DisplaysChanged).unwrap();
        }
        app.sender
            .send(Event::Selection {
                request_id: id,
                display_id: 9,
                action: overlay::Action::Select(geometry::PixelRect {
                    x: 0,
                    y: 0,
                    width: 20,
                    height: 20,
                }),
            })
            .unwrap();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::logic(&mut app, ui.ctx(), &mut frame);
            eframe::App::ui(&mut app, ui, &mut frame);
        });
        output.textures_delta.clear();
        assert!(matches!(app.phase, Phase::Idle));
        assert_eq!(app.active_display, None);
        assert!(
            pixels.upgrade().is_none(),
            "old capture pixels must be released"
        );
        assert_eq!(app.session.pins.len(), 1);
        assert!(app.session.pins[&1].locked());
        assert!(Arc::ptr_eq(
            &app.session.pins[&1].content.bitmap().pixels,
            &preserved
        ));
        assert_eq!(app.layers.keys().copied().collect::<Vec<_>>(), vec![0]);
        assert!(app.layers.values().all(|layer| layer.selection.is_none()));
        assert!(
            !output.viewport_output.contains_key(&layer_id(9)),
            "the backend must retire the removed display viewport"
        );
        assert_idle_layer(&output, app.layers[&0].viewport_id());
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|command| matches!(command, egui::OutputCommand::CopyImage(_)))
        );
        // The old native callback must not focus, reposition or revive a layer.
        let viewport = layer_id(9);
        if !selecting {
            assert_idle_layer(&old, viewport);
            if !old.viewport_output.contains_key(&viewport) {
                // No callback can survive if the host never mapped an idle layer.
                assert!(app.events.try_recv().is_err());
                continue;
            }
        }
        let mut input = egui::RawInput {
            viewport_id: viewport,
            ..Default::default()
        };
        input
            .viewports
            .insert(viewport, egui::ViewportInfo::default());
        let mut stale = ctx.run_ui(input, |ui| {
            old.viewport_output[&viewport]
                .viewport_ui_cb
                .as_ref()
                .unwrap()(ui)
        });
        stale.textures_delta.clear();
        assert!(
            stale.viewport_output.get(&viewport).is_none_or(|viewport| {
                !viewport.commands.iter().any(|command| {
                    matches!(
                        command,
                        ViewportCommand::Focus
                            | ViewportCommand::OuterPosition(_)
                            | ViewportCommand::InnerSize(_)
                            | ViewportCommand::Visible(true)
                            | ViewportCommand::MousePassthrough(false)
                    )
                })
            }),
            "a retired callback must not restore input, focus or geometry"
        );
        assert!(app.events.try_recv().is_err());
    }
}

#[test]
fn display_notification_during_refresh_keeps_replacement_layers_stale() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let generation = app.display_generation.clone();
    let sender = app.sender.clone();
    app.refresh_displays(&ctx, || {
        generation.fetch_add(1, Ordering::AcqRel);
        sender.send(Event::DisplaysChanged).unwrap();
        Ok(vec![fixtures::display()])
    });
    assert!(!app.display_layout_is_current());
    app.capture_command(&ctx);
    assert!(
        app.capture_worker.is_none(),
        "an unsettled layout cannot start capture"
    );
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    output.textures_delta.clear();
    let stale = app.layers[&0].viewport_id();
    assert_idle_layer(&output, stale);
    if let Some(layer) = output.viewport_output.get(&stale) {
        assert_eq!(layer.builder.visible, Some(false));
    }
    let mut frame = eframe::Frame::_new_kittest();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        eframe::App::logic(&mut app, ui.ctx(), &mut frame);
    });
    output.textures_delta.clear();
    assert!(app.display_layout_is_current());
    assert_ne!(app.layers[&0].viewport_id(), stale);
    assert!(!output.viewport_output.contains_key(&stale));
    assert!(matches!(app.phase, Phase::Idle));
}

#[test]
fn display_notification_before_pin_frame_cannot_complete_an_expired_capture() {
    let ctx = egui::Context::default();
    let mut app = app();
    let previous = Arc::new(ColorImage::filled([3, 5], egui::Color32::BLUE));
    let clipboard = BrowserSession::install(&ctx);
    clipboard.set_image(Some(previous.clone()));
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    let selected = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.selection_action(
            id,
            0,
            overlay::Action::Select(geometry::PixelRect {
                x: 0,
                y: 0,
                width: 20,
                height: 20,
            }),
            ctx,
        );
    });
    app.display_generation.fetch_add(1, Ordering::AcqRel);
    let invalidated = acknowledge_pin_frame(&mut app, &ctx, 1);
    assert!(selected.platform_output.commands.is_empty());
    assert!(invalidated.platform_output.commands.is_empty());
    assert_eq!(clipboard.image(), Some(previous));
    assert!(
        app.session.pins.is_empty(),
        "an invalidated pending pin must be released"
    );
    assert!(matches!(app.phase, Phase::Idle));
}

#[test]
fn display_reconfiguration_clears_every_capture_and_hint_state() {
    for state in [
        "idle",
        "capturing",
        "selecting",
        "pending_pin",
        "preparing_hint",
        "visible_hint",
    ] {
        for no_displays in [false, true] {
            let ctx = egui::Context::default();
            ctx.set_embed_viewports(false);
            let mut app = tiny_pin_app(&ctx);
            app.home_visible = false;
            app.set_pin_locked(1, true, &ctx);
            let preserved = app.session.pins[&1].content.bitmap().pixels.clone();
            let id = app.start_capture_request();
            if matches!(state, "selecting" | "pending_pin") {
                app.accept_capture(id, Ok(vec![fixtures::windows()]), None, &ctx);
                if state == "pending_pin" {
                    app.selection_action(
                        id,
                        0,
                        overlay::Action::Select(geometry::PixelRect {
                            x: 0,
                            y: 0,
                            width: 20,
                            height: 20,
                        }),
                        &ctx,
                    );
                }
            } else if state != "capturing" {
                app.reset_capture(&ctx);
            }
            if matches!(state, "preparing_hint" | "visible_hint") {
                app.show_unlock_hint(1, None, &ctx);
                if state == "visible_hint" {
                    let hint = app.layer_presentation.as_ref().unwrap().raised.clone();
                    app.handle_event(
                        Event::Layer(hint.clone(), LayerReport::Measured(0, test_hint_bounds())),
                        &ctx,
                    );
                    app.handle_event(Event::Layer(hint, LayerReport::Visible(0)), &ctx);
                }
            }
            let old_hint = app
                .layer_presentation
                .as_ref()
                .map(|hint| hint.raised.clone());
            let old_viewport = app.layers[&0].viewport_id();
            // Reuse a physical ID while changing its origin, size and density;
            // then repeat invalidation before the new surfaces have painted.
            for pass in 0..3 {
                app.refresh_displays(&ctx, || {
                    Ok(if no_displays {
                        Vec::new()
                    } else {
                        vec![Display {
                            id: 0,
                            origin: [-800.0, -600.0],
                            size: [800.0, 600.0],
                            scale: 1.0 + pass as f32 * 0.5,
                        }]
                    })
                });
            }
            if let Some(hint) = old_hint {
                app.handle_event(
                    Event::Layer(hint.clone(), LayerReport::Measured(0, test_hint_bounds())),
                    &ctx,
                );
                app.handle_event(Event::Layer(hint, LayerReport::Visible(0)), &ctx);
            }
            app.handle_event(
                Event::Ready {
                    request_id: id,
                    result: Ok(vec![fixtures::snapshot()]),
                    pointer: None,
                },
                &ctx,
            );
            app.handle_event(Event::PinFrameDrawn(2), &ctx);
            app.selection_action(id, 0, overlay::Action::Activate, &ctx);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.show_layers(ui.ctx());
                app.paint_pending_layers(ui.ctx());
            });
            output.textures_delta.clear();
            assert!(matches!(app.phase, Phase::Idle), "state={state}");
            assert!(app.layer_presentation.is_none());
            assert_eq!(
                app.session.pins.len(),
                1,
                "only the completed pin survives, state={state}"
            );
            assert!(app.session.pins[&1].locked());
            assert!(Arc::ptr_eq(
                &app.session.pins[&1].content.bitmap().pixels,
                &preserved
            ));
            assert!(!app.home_visible);
            assert!(!output.viewport_output.contains_key(&old_viewport));
            for layer in app.layers.values() {
                assert!(layer.selection.is_none());
                assert_idle_layer(&output, layer.viewport_id());
            }
            assert!(
                app.capture_worker.is_none(),
                "hot-plug cannot start a capture"
            );
        }
    }
}

#[test]
fn display_notification_after_event_drain_rejects_ready_and_selection() {
    for selecting in [false, true] {
        let ctx = egui::Context::default();
        let mut app = app();
        let id = app.start_capture_request();
        if selecting {
            app.accept_capture(id, Ok(vec![fixtures::windows()]), None, &ctx);
        }
        // The root already took its event batch. A synchronous native call can
        // now deliver a display notification before the next event is consumed.
        app.display_generation.fetch_add(1, Ordering::AcqRel);
        app.sender.send(Event::DisplaysChanged).unwrap();
        let event = if selecting {
            Event::Selection {
                request_id: id,
                display_id: 0,
                action: overlay::Action::Select(geometry::PixelRect {
                    x: 0,
                    y: 0,
                    width: 20,
                    height: 20,
                }),
            }
        } else {
            Event::Ready {
                request_id: id,
                result: Ok(vec![fixtures::windows()]),
                pointer: None,
            }
        };
        let mut event = Some(event);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            if let Some(event) = event.take() {
                app.handle_event(event, ui.ctx());
            }
            app.show_layers(ui.ctx());
        });
        output.textures_delta.clear();
        assert!(
            app.session.pins.is_empty(),
            "an expired crop must not create a pin"
        );
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|command| { matches!(command, egui::OutputCommand::CopyImage(_)) }),
            "an expired crop must not reach the clipboard"
        );
        assert!(
            matches!(app.phase, Phase::Idle),
            "late results must not revive selection"
        );
        assert!(app.layers.values().all(|layer| layer.selection.is_none()));
    }
}

#[test]
fn display_notification_cannot_republish_a_highlight_from_the_old_capture() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let snapshot = fixtures::windows();
    let bounds =
        egui::Rect::from_min_size(egui::Pos2::ZERO, snapshot.display.logical_size().into());
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![snapshot]), None, &ctx);
    #[cfg(target_os = "windows")]
    prepare_capture_layers(&mut app, &ctx);
    let viewport = layer_id(0);
    let paint = |app: &Snip2Pin, viewport: ViewportId| {
        let mut root = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
        root.textures_delta.clear();
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(bounds),
            events: vec![egui::Event::PointerMoved(egui::pos2(40.0, 40.0))],
            ..Default::default()
        };
        input
            .viewports
            .insert(viewport, egui::ViewportInfo::default());
        let mut output = ctx.run_ui(input, |ui| {
            root.viewport_output[&viewport]
                .viewport_ui_cb
                .as_ref()
                .unwrap()(ui)
        });
        output.textures_delta.clear();
        output
    };
    let highlighted = |output: &egui::FullOutput| {
        output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == ui::style::OVERLAY.highlight
    ))
    };
    assert!(
        highlighted(&paint(&app, viewport)),
        "the fixture must first draw a real capture highlight"
    );
    // Reconfiguration can be delivered during native window preparation, after
    // root event draining but before that pass publishes deferred callbacks.
    app.display_generation.fetch_add(1, Ordering::AcqRel);
    app.sender.send(Event::DisplaysChanged).unwrap();
    let invalid = paint(&app, viewport);
    assert!(
        !highlighted(&invalid),
        "republishing must not attach the new display generation to old screenshot pixels and window regions"
    );
    assert!(
        !invalid.viewport_output[&viewport]
            .commands
            .contains(&ViewportCommand::Focus)
    );
    assert_eq!(
        invalid.viewport_output[&viewport].builder.visible,
        Some(false)
    );
    assert_eq!(
        invalid.viewport_output[&viewport].builder.mouse_passthrough,
        Some(true)
    );
    let mut cleared = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::logic(&mut app, ui.ctx(), &mut frame);
        eframe::App::ui(&mut app, ui, &mut frame);
    });
    cleared.textures_delta.clear();
    assert!(matches!(app.phase, Phase::Idle));
    assert!(
        !cleared.viewport_output.contains_key(&viewport),
        "the previously highlighted native surface must be retired even when its display remains connected"
    );
    let current = app.layers[&0].viewport_id();
    assert_ne!(
        current, viewport,
        "the new idle layer must not reuse the old painted window"
    );
    assert_idle_layer(&cleared, current);
    if cleared.viewport_output.contains_key(&current) {
        assert!(!highlighted(&paint(&app, current)));
    }
}

#[test]
fn display_refresh_failure_releases_layers_and_new_topology_stays_idle() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    setup.textures_delta.clear();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.refresh_displays(ui.ctx(), || Err("display query fixture failure".into()));
        app.show_layers(ui.ctx());
    });
    output.textures_delta.clear();
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.layers.is_empty());
    assert!(!output.viewport_output.contains_key(&layer_id(0)));
    let mut added = fixtures::display();
    added.id = 9;
    added.origin = [680.0, -420.0];
    for _ in 0..2 {
        app.refresh_displays(&ctx, || Ok(vec![added.clone(), fixtures::display()]));
        assert!(matches!(app.phase, Phase::Idle));
        assert_eq!(app.layers.len(), 2);
        assert!(app.layers.values().all(|layer| layer.selection.is_none()));
        assert!(
            app.capture_worker.is_none(),
            "display changes cannot trigger a screenshot"
        );
    }
    let next = app.start_capture_request();
    let mut snapshot = fixtures::snapshot();
    snapshot.display = added;
    app.accept_capture(next, Ok(vec![snapshot]), None, &ctx);
    assert_eq!(app.active_display, Some(9));
}

#[test]
fn cancelled_capture_callback_cannot_keep_painting_window_highlights() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let snapshot = fixtures::windows();
    let bounds =
        egui::Rect::from_min_size(egui::Pos2::ZERO, snapshot.display.logical_size().into());
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![snapshot]), None, &ctx);
    #[cfg(target_os = "windows")]
    prepare_capture_layers(&mut app, &ctx);
    let viewport = app.layers[&0].viewport_id();
    let mut root = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    root.textures_delta.clear();
    let callback = root.viewport_output[&viewport]
        .viewport_ui_cb
        .as_ref()
        .unwrap()
        .clone();
    app.reset_capture(&ctx);
    // A hidden Home can leave this old deferred callback installed until the
    // requested full pass publishes the idle callback. It must already be dead.
    let mut input = egui::RawInput {
        viewport_id: viewport,
        screen_rect: Some(bounds),
        events: vec![egui::Event::PointerMoved(egui::pos2(40.0, 40.0))],
        ..Default::default()
    };
    input
        .viewports
        .insert(viewport, egui::ViewportInfo::default());
    let mut output = ctx.run_ui(input, |ui| callback(ui));
    output.textures_delta.clear();
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == ui::style::OVERLAY.highlight
    )), "a cancelled callback must not highlight windows under the pointer");
    assert!(
        !output.viewport_output[&viewport]
            .commands
            .contains(&ViewportCommand::Focus)
    );
    assert!(
        output.viewport_output[&viewport]
            .commands
            .contains(&ViewportCommand::MousePassthrough(true))
    );
    assert!(
        output.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::RequestPaintWhileHidden)
    );
    assert!(app.events.try_recv().is_err());
}

#[test]
fn display_change_releases_input_even_when_home_only_runs_logic() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    app.home_visible = false;
    let id = app.start_capture_request();
    let mut snapshot = fixtures::snapshot();
    snapshot.display.id = 9;
    app.accept_capture(id, Ok(vec![snapshot]), None, &ctx);
    let mut published = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    published.textures_delta.clear();
    app.sender.send(Event::DisplaysChanged).unwrap();
    let mut frame = eframe::Frame::_new_kittest();
    let logic = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut frame);
    });
    assert!(matches!(app.phase, Phase::Idle));
    let retired = &logic.viewport_commands[&layer_id(9)];
    assert_eq!(
        retired,
        &[
            ViewportCommand::MousePassthrough(true),
            ViewportCommand::Close
        ]
    );
    let root_paints = logic.viewport_commands[&ViewportId::ROOT]
        .iter()
        .filter(|command| **command == ViewportCommand::RequestPaintWhileHidden)
        .count();
    assert_eq!(root_paints, 1, "publish the replacement viewport once");
    let mut complete = ctx.run_ui(egui::RawInput::default(), |ui| {
        eframe::App::logic(&mut app, ui.ctx(), &mut frame);
        eframe::App::ui(&mut app, ui, &mut frame);
    });
    complete.textures_delta.clear();
    assert!(!complete.viewport_output.contains_key(&layer_id(9)));
    assert_idle_layer(&complete, app.layers[&0].viewport_id());
    assert!(!app.home_visible, "hot-plug must not activate Home");
}

#[test]
fn every_monitor_gets_a_layer_and_pin_uses_that_monitors_origin() {
    let ctx = egui::Context::default();
    let mut app = app();
    let mut left = fixtures::snapshot();
    left.display.id = 9;
    left.display.origin = [-680.0, -100.0];
    let origin = left.display.position();
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot(), left]), None, &ctx);
    assert_eq!(app.layers.len(), 2);
    assert_eq!(app.active_display, Some(0));
    app.selection_action(id, 9, overlay::Action::Activate, &ctx);
    assert_eq!(app.active_display, Some(9));
    app.selection_action(
        id,
        9,
        overlay::Action::Select(geometry::PixelRect {
            x: 96,
            y: 60,
            width: 192,
            height: 120,
        }),
        &ctx,
    );
    let pin = app.session.pins.values().next().expect("pin created");
    assert_eq!(
        pin.window.initial.min,
        egui::pos2(origin[0] + 68.0, origin[1] + 42.0)
    );
    assert_eq!(pin.window.initial.size(), egui::vec2(136.0, 84.0));
    assert!(matches!(
        app.phase,
        Phase::Selecting(PinSelection {
            pending_pin: Some(_),
            ..
        })
    ));
    app.reset_capture(&ctx);
    assert_eq!(app.active_display, None);
    assert!(app.layers.values().all(|layer| layer.selection.is_none()));
    assert_eq!(app.session.pins.len(), 1);
}

#[test]
fn canceled_and_stale_selections_release_buffers_without_creating_pins() {
    let ctx = egui::Context::default();
    let mut app = app();
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.selection_action(id + 1, 0, overlay::Action::Cancel, &ctx);
    assert!(matches!(app.phase, Phase::Selecting(_)));
    app.selection_action(id, 0, overlay::Action::Cancel, &ctx);
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.layers.values().all(|layer| layer.selection.is_none()));
    assert!(app.session.pins.is_empty());
}

fn acknowledge_pin_frame(
    app: &mut Snip2Pin,
    ctx: &egui::Context,
    pin_id: u64,
) -> egui::LogicOutput {
    app.sender
        .send(Event::PinFrameDrawn(pin_id))
        .expect("pin frame event");
    ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(app, ctx, &mut eframe::Frame::_new_kittest());
    })
}

fn assert_demo_image(ctx: &egui::Context, output: &egui::PlatformOutput, expected: &ColorImage) {
    assert!(output.commands.is_empty(), "copy must stay in memory");
    assert_eq!(
        BrowserSession::install(ctx).image().as_deref(),
        Some(expected)
    );
}

#[test]
fn successful_selection_copies_only_cropped_pixels_once_and_can_copy_again() {
    let ctx = egui::Context::default();
    let mut app = app();
    let snapshot = fixtures::snapshot();
    let rect = geometry::PixelRect {
        x: 3,
        y: 5,
        width: 7,
        height: 9,
    };
    let expected = capture::crop(&snapshot.pixels, rect).expect("valid crop");
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![snapshot]), None, &ctx);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.selection_action(id + 1, 0, overlay::Action::Select(rect), ui.ctx());
        assert!(
            app.session.pins.is_empty(),
            "stale selections cannot copy or create pins"
        );
        app.selection_action(id, 0, overlay::Action::Select(rect), ui.ctx());
        app.selection_action(id, 0, overlay::Action::Select(rect), ui.ctx());
    });
    output.textures_delta.clear();
    assert!(output.platform_output.commands.is_empty());
    let output = acknowledge_pin_frame(&mut app, &ctx, 1);
    assert_demo_image(&ctx, &output.platform_output, &expected);
    let replacement = Arc::new(ColorImage::filled([2, 2], egui::Color32::BLUE));
    let clipboard = BrowserSession::install(&ctx);
    clipboard.set_image(Some(replacement.clone()));
    let duplicate = acknowledge_pin_frame(&mut app, &ctx, 1);
    assert_demo_image(&ctx, &duplicate.platform_output, &replacement);
    assert_eq!(app.session.pins[&1].content.bitmap().pixels, expected);

    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: false },
                Default::default(),
            ),
            ui.ctx(),
        )
    });
    output.textures_delta.clear();
    assert_demo_image(&ctx, &output.platform_output, &expected);
    app.session.pins.take_unlocked(1);
    clipboard.set_image(Some(replacement.clone()));
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: false },
                Default::default(),
            ),
            ui.ctx(),
        )
    });
    output.textures_delta.clear();
    assert_demo_image(&ctx, &output.platform_output, &replacement);
}

#[test]
fn clicking_a_recognized_window_pins_and_copies_the_frozen_region_once() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let mut snapshot = fixtures::snapshot();
    snapshot.display.origin = [-1000.0, 200.0];
    snapshot.display.size = [480.0, 300.0];
    snapshot.display.scale = 2.0;
    snapshot.windows = vec![capture::WindowBounds {
        origin: [-950.5, 225.5],
        size: [100.0, 75.0],
    }]
    .into();
    let metadata = Arc::downgrade(&snapshot.windows);
    let expected_rect = if cfg!(target_os = "macos") {
        geometry::PixelRect {
            x: 98,
            y: 50,
            width: 202,
            height: 152,
        }
    } else {
        geometry::PixelRect {
            x: 99,
            y: 51,
            width: 200,
            height: 150,
        }
    };
    let expected = capture::crop(&snapshot.pixels, expected_rect).expect("known source crop");
    let bounds =
        egui::Rect::from_min_size(egui::Pos2::ZERO, snapshot.display.logical_size().into());
    let session = app.start_capture_request();
    app.accept_capture(session, Ok(vec![snapshot]), None, &ctx);
    #[cfg(target_os = "windows")]
    prepare_capture_layers(&mut app, &ctx);
    let mut layers = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    layers.textures_delta.clear();
    let viewport = layer_id(0);
    let paint = layers.viewport_output[&viewport]
        .viewport_ui_cb
        .as_ref()
        .expect("real selection callback");
    let point = bounds.min + bounds.size() * egui::vec2(160.0 / 960.0, 100.0 / 600.0);
    for (index, events) in [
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
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(bounds),
            events,
            ..Default::default()
        };
        input.viewports.insert(
            viewport,
            egui::ViewportInfo {
                inner_rect: Some(bounds),
                native_pixels_per_point: Some(2.0),
                ..Default::default()
            },
        );
        let mut layer = ctx.run_ui(input, |ui| paint(ui));
        layer.textures_delta.clear();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::logic(&mut app, ui.ctx(), &mut frame);
            eframe::App::ui(&mut app, ui, &mut frame);
        });
        output.textures_delta.clear();
        assert!(output.platform_output.commands.is_empty());
        if index == 2 {
            assert_eq!(app.session.pins.len(), 1);
            assert_eq!(app.session.pins[&1].content.bitmap().pixels, expected);
        } else {
            assert!(app.session.pins.is_empty());
        }
    }
    let output = acknowledge_pin_frame(&mut app, &ctx, 1);
    assert_demo_image(&ctx, &output.platform_output, &expected);
    assert!(
        metadata.upgrade().is_none(),
        "window metadata lasts only for its capture session"
    );
}

#[test]
fn canceled_and_invalid_selections_leave_the_clipboard_untouched() {
    for rect in [
        None,
        Some(geometry::PixelRect {
            x: 0,
            y: 0,
            width: 0,
            height: 1,
        }),
        Some(geometry::PixelRect {
            x: u32::MAX,
            y: 1,
            width: 1,
            height: 1,
        }),
        Some(geometry::PixelRect {
            x: 0,
            y: 0,
            width: 0,
            height: 8,
        }),
        Some(geometry::PixelRect {
            x: 0,
            y: 0,
            width: 8,
            height: 0,
        }),
    ] {
        let ctx = egui::Context::default();
        let mut app = app();
        let id = app.start_capture_request();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, ui.ctx());
            app.selection_action(
                id,
                0,
                rect.map_or(overlay::Action::Cancel, overlay::Action::Select),
                ui.ctx(),
            );
        });
        output.textures_delta.clear();
        assert!(output.platform_output.commands.is_empty());
        assert!(app.session.pins.is_empty());
    }
}

#[test]
fn single_pixel_selections_copy_the_original_without_an_application_size_floor() {
    for scale in [1.0_f32, 1.5, 2.0, 3.0] {
        for valid in [false, true] {
            let ctx = egui::Context::default();
            let mut app = app();
            let session = app.start_capture_request();
            let mut snapshot = fixtures::snapshot();
            snapshot.display.scale = scale;
            snapshot.display.size = if cfg!(target_os = "macos") {
                [64.0; 2]
            } else {
                [64.0 * scale; 2]
            };
            snapshot.pixels = Arc::new(ColorImage::filled(
                [(64.0 * scale) as usize; 2],
                egui::Color32::WHITE,
            ));
            let edge = u32::from(valid);
            let rect = geometry::PixelRect {
                x: 0,
                y: 0,
                width: edge,
                height: edge,
            };
            app.accept_capture(session, Ok(vec![snapshot]), None, &ctx);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.selection_action(session, 0, overlay::Action::Select(rect), ui.ctx());
            });
            output.textures_delta.clear();
            assert_eq!(app.session.pins.len(), usize::from(valid));
            assert!(output.platform_output.commands.is_empty());
            if valid {
                assert_eq!(
                    app.session.pins[&1].content.bitmap().pixels.resolution(),
                    [edge as usize; 2]
                );
                assert!(
                    (app.session.pins[&1].window.initial.width() - scale.recip()).abs() < 0.00001
                );
                assert!(
                    (app.session.pins[&1].window.initial.height() - scale.recip()).abs() < 0.00001
                );
                let output = acknowledge_pin_frame(&mut app, &ctx, 1);
                let pixel = ColorImage::filled([1, 1], egui::Color32::WHITE);
                assert_demo_image(&ctx, &output.platform_output, &pixel);
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn menu_bar_constrained_layer_waits_before_painting_the_full_desktop() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut setup = ctx.run_ui(
        egui::RawInput {
            max_texture_side: Some(4096),
            ..Default::default()
        },
        |_| {},
    );
    setup.textures_delta.clear();
    let mut app = app();
    app.test_fixtures = false;
    let mut snapshot = fixtures::snapshot();
    snapshot.display.size = [1440.0, 900.0];
    snapshot.pixels = Arc::new(ColorImage::filled([2880, 1800], egui::Color32::TRANSPARENT));
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![snapshot]), None, &ctx);
    let layer = layer_id(0);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    let texture = output
        .textures_delta
        .set
        .iter()
        .find_map(|(id, updates)| {
            updates
                .iter()
                .any(|update| update.image.resolution() == [2880, 1800])
                .then_some(*id)
        })
        .expect("uploaded capture texture");
    output.textures_delta.clear();
    let paint = output.viewport_output[&layer]
        .viewport_ui_cb
        .as_ref()
        .expect("native layer callback");
    for (size, should_paint) in [([1440.0, 870.0], false), ([1440.0, 900.0], true)] {
        let mut input = egui::RawInput {
            viewport_id: layer,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())),
            ..Default::default()
        };
        input.viewports.insert(layer, egui::ViewportInfo::default());
        let mut frame = ctx.run_ui(input, |ui| paint(ui));
        frame.textures_delta.clear();
        let images: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh.calc_bounds()),
                _ => None,
            })
            .collect();
        if should_paint {
            let expected = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
            assert!(
                !images.is_empty() && images.iter().all(|image| *image == expected),
                "Retina desktop must retain its full dimensions and aspect ratio"
            );
        } else {
            assert!(
                images.is_empty(),
                "never paint a vertically compressed desktop"
            );
        }
    }
}

#[test]
fn native_image_paints_observed_geometry_without_repositioning_or_resize_compensation() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let session = app.start_capture_request();
    app.accept_capture(session, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.selection_action(
        session,
        0,
        overlay::Action::Select(geometry::PixelRect {
            x: 96,
            y: 60,
            width: 192,
            height: 120,
        }),
        &ctx,
    );
    let texture = app.session.pins[&1].content.bitmap().texture.id();
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    setup.textures_delta.clear();
    let paint = setup.viewport_output[&pin_id(1)]
        .viewport_ui_cb
        .as_ref()
        .expect("image callback");
    for (index, actual) in [
        egui::Rect::from_min_size(egui::pos2(104.0, 103.0), egui::vec2(193.0, 121.0)),
        egui::Rect::from_min_size(egui::pos2(54.0, 103.0), egui::vec2(243.0, 151.0)),
        egui::Rect::from_min_size(egui::pos2(54.0, 63.0), egui::vec2(283.0, 191.0)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut input = egui::RawInput {
            viewport_id: pin_id(1),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, actual.size())),
            ..Default::default()
        };
        input.viewports.insert(
            pin_id(1),
            egui::ViewportInfo {
                inner_rect: Some(actual),
                outer_rect: Some(actual),
                ..Default::default()
            },
        );
        let mut output = ctx.run_ui(input, |ui| {
            paint(ui);
            if index == 1 && ui.ctx().current_pass_index() == 0 {
                ui.ctx().request_discard("repeat native image pass");
            }
        });
        output.textures_delta.clear();
        let painted = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh.calc_bounds()),
                _ => None,
            })
            .expect("image painted");
        assert_eq!(
            painted,
            egui::Rect::from_min_size(egui::Pos2::ZERO, actual.size())
        );
        assert!(
            output.viewport_output[&pin_id(1)]
                .commands
                .iter()
                .all(|command| !matches!(
                    command,
                    ViewportCommand::OuterPosition(_) | ViewportCommand::InnerSize(_)
                ))
        );
    }
    assert_eq!(
        app.events
            .try_iter()
            .filter(|event| matches!(event, Event::PinFrameDrawn(1)))
            .count(),
        1
    );
    let mut copied = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: false },
                Default::default(),
            ),
            ui.ctx(),
        )
    });
    copied.textures_delta.clear();
    assert_demo_image(&ctx, &copied.platform_output, &original);
}

#[test]
fn top_edge_pin_finishes_capture_when_the_system_moves_it_below_the_menu_bar() {
    for height in [120, 600] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = app();
        let id = app.start_capture_request();
        let snapshot = fixtures::snapshot();
        let menu_bar_bottom = snapshot.display.position()[1] + 28.0;
        app.accept_capture(id, Ok(vec![snapshot]), None, &ctx);
        app.selection_action(
            id,
            0,
            overlay::Action::Select(geometry::PixelRect {
                x: 96,
                y: 0,
                width: 192,
                height,
            }),
            &ctx,
        );
        let viewport = ViewportId::from_hash_of(("pin", 1_u64));
        let texture = app.session.pins[&1].content.bitmap().texture.id();
        let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
        setup.textures_delta.clear();
        let output = &setup.viewport_output[&viewport];
        let paint = output.viewport_ui_cb.as_ref().expect("pin callback");
        let mut actual = egui::Rect::from_min_size(
            output.builder.position.expect("position"),
            output.builder.inner_size.expect("size"),
        );
        let mut painted = false;
        for _ in 0..4 {
            actual = actual.translate(egui::vec2(0.0, (menu_bar_bottom - actual.min.y).max(0.0)));
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, actual.size())),
                ..Default::default()
            };
            input.viewports.insert(
                viewport,
                egui::ViewportInfo {
                    inner_rect: Some(actual),
                    outer_rect: Some(actual),
                    ..Default::default()
                },
            );
            let mut frame = ctx.run_ui(input, |ui| paint(ui));
            frame.textures_delta.clear();
            painted |= frame.shapes.iter().any(|shape| {
                matches!(&shape.shape,
            egui::Shape::Mesh(mesh) if mesh.texture_id == texture)
            });
            for command in &frame.viewport_output[&viewport].commands {
                match command {
                    ViewportCommand::InnerSize(size) => {
                        actual = egui::Rect::from_min_size(actual.min, *size)
                    }
                    ViewportCommand::OuterPosition(position) => {
                        actual = egui::Rect::from_min_size(*position, actual.size())
                    }
                    _ => {}
                }
            }
        }
        let mut input = egui::RawInput::default();
        input.viewports.insert(
            viewport,
            egui::ViewportInfo {
                inner_rect: Some(actual),
                native_pixels_per_point: Some(1.0),
                ..Default::default()
            },
        );
        let copied = ctx.run_logic(&input, |ctx| {
            eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        assert!(
            painted,
            "top-edge capture must reveal the moved pin and finish, instead of endlessly retrying an impossible desktop position"
        );
        assert_demo_image(
            &ctx,
            &copied.platform_output,
            &app.session.pins[&1].content.bitmap().pixels,
        );
        assert!(matches!(app.phase, Phase::Idle));
        assert!(app.layers.values().all(|layer| layer.selection.is_none()));
        if height == 120 {
            let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| app.paste(None, ctx));
            assert_eq!(
                app.session.pins[&2].window.initial,
                actual.translate(egui::vec2(16.0, 16.0)),
                "paste follows the confirmed pin position"
            );
        }
    }
}

#[test]
fn image_fills_resized_and_zoomed_viewports_without_global_geometry() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let session = app.start_capture_request();
    app.accept_capture(session, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.selection_action(
        session,
        0,
        overlay::Action::Select(geometry::PixelRect {
            x: 96,
            y: 60,
            width: 480,
            height: 300,
        }),
        &ctx,
    );
    let texture = app.session.pins[&1].content.bitmap().texture.id();
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    setup.textures_delta.clear();
    let paint = setup.viewport_output[&pin_id(1)]
        .viewport_ui_cb
        .as_ref()
        .expect("pin callback");
    for zoom in [1.0, 1.25, 2.0] {
        ctx.set_zoom_factor(zoom);
        let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
        warmup.textures_delta.clear();
        for size in [
            egui::vec2(480.0, 300.0),
            egui::vec2(80.0, 50.0),
            egui::vec2(120.0, 70.0),
            egui::vec2(640.0, 400.0),
        ] {
            let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            for hovered in [true, false] {
                let mut input = egui::RawInput {
                    viewport_id: pin_id(1),
                    screen_rect: Some(bounds),
                    events: vec![if hovered {
                        egui::Event::PointerMoved(bounds.center())
                    } else {
                        egui::Event::PointerGone
                    }],
                    ..Default::default()
                };
                input.viewports.insert(
                    pin_id(1),
                    egui::ViewportInfo {
                        native_pixels_per_point: Some(1.5),
                        inner_rect: None,
                        outer_rect: None,
                        ..Default::default()
                    },
                );
                let mut output = ctx.run_ui(input, |ui| {
                    paint(ui);
                    if ui.ctx().current_pass_index() == 0 {
                        ui.ctx().request_discard("repeat local viewport pass");
                    }
                });
                output.textures_delta.clear();
                assert_eq!(output.pixels_per_point, 1.5 * zoom);
                let image = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Mesh(mesh) if mesh.texture_id == texture => {
                        Some(mesh.calc_bounds())
                    }
                    _ => None,
                });
                assert_eq!(image, Some(bounds));
                assert!(output.viewport_output.values().all(|viewport| {
                    viewport.commands.iter().all(|command| {
                        !matches!(
                            command,
                            ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
                        )
                    })
                }));
            }
        }
    }
}

#[test]
fn pending_pin_can_be_closed_before_native_geometry_is_ready() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.selection_action(
        id,
        0,
        overlay::Action::Select(geometry::PixelRect {
            x: 96,
            y: 0,
            width: 192,
            height: 120,
        }),
        &ctx,
    );
    let texture = app.session.pins[&1].content.bitmap().texture.id();
    let viewport = ViewportId::from_hash_of(("pin", 1_u64));
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    setup.textures_delta.clear();
    let paint = setup.viewport_output[&viewport]
        .viewport_ui_cb
        .as_ref()
        .expect("pin callback");
    let mut input = egui::RawInput {
        viewport_id: viewport,
        ..Default::default()
    };
    input.viewports.insert(
        viewport,
        egui::ViewportInfo {
            events: vec![egui::ViewportEvent::Close],
            ..Default::default()
        },
    );
    let mut frame = ctx.run_ui(input, |ui| paint(ui));
    frame.textures_delta.clear();
    assert!(matches!(
        app.events.try_recv(),
        Ok(Event::Pin(PinAction::ClosePin(1), _))
    ));
    app.close_pin(1, &ctx);
    assert!(app.session.pins.is_empty());
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.layers.values().all(|layer| layer.selection.is_none()));
    let mut input = egui::RawInput {
        viewport_id: viewport,
        ..Default::default()
    };
    input.viewports.entry(viewport).or_default();
    let mut late = ctx.run_ui(input, |ui| paint(ui));
    let texture_released = late.textures_delta.free.contains(&texture);
    late.textures_delta.clear();
    assert!(
        texture_released,
        "retaining a callback must not retain the closed pin's texture"
    );
}

#[test]
fn stale_unlocked_callback_cannot_close_a_newly_locked_pin() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let viewport = pin_id(1);
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    setup.textures_delta.clear();
    let paint = setup.viewport_output[&viewport]
        .viewport_ui_cb
        .as_ref()
        .expect("unlocked callback");
    app.toggle_pin_lock(1, &ctx);
    let mut input = egui::RawInput {
        viewport_id: viewport,
        ..Default::default()
    };
    input.viewports.insert(
        viewport,
        egui::ViewportInfo {
            events: vec![egui::ViewportEvent::Close],
            ..Default::default()
        },
    );
    let mut child = ctx.run_ui(input, |ui| paint(ui));
    child.textures_delta.clear();
    // eframe retains a child window while root logic still registers its viewport.
    let mut root = ctx.run_ui(egui::RawInput::default(), |ui| {
        eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
    });
    root.textures_delta.clear();
    assert!(app.session.pins[&1].locked());
    assert!(root.viewport_output.contains_key(&viewport));
    assert!(
        !root.viewport_output[&viewport]
            .commands
            .contains(&ViewportCommand::Close)
    );
}

#[test]
fn cancelling_capture_preserves_a_locked_pending_pin() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let session = app.start_capture_request();
    app.accept_capture(session, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.selection_action(
        session,
        0,
        overlay::Action::Select(geometry::PixelRect {
            x: 96,
            y: 0,
            width: 192,
            height: 120,
        }),
        &ctx,
    );
    let pixels = Arc::downgrade(&app.session.pins[&1].content.bitmap().pixels);
    app.toggle_pin_lock(1, &ctx);
    app.cancel_capture(&ctx);
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.layers.values().all(|layer| layer.selection.is_none()));
    assert!(app.session.pins[&1].locked());
    assert!(pixels.upgrade().is_some());
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    output.textures_delta.clear();
    assert!(output.viewport_output.contains_key(&pin_id(1)));
    app.toggle_pin_lock(1, &ctx);
    app.close_pin(1, &ctx);
    assert!(
        pixels.upgrade().is_none(),
        "unlock and close releases the original"
    );
}

#[test]
fn selection_escape_cancels_a_pending_pin_and_releases_capture_layers() {
    let ctx = egui::Context::default();
    let mut app = app();
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.selection_action(
        id,
        0,
        overlay::Action::Select(geometry::PixelRect {
            x: 96,
            y: 0,
            width: 192,
            height: 120,
        }),
        &ctx,
    );
    assert_eq!(app.session.pins.len(), 1);
    app.selection_action(id, 0, overlay::Action::Cancel, &ctx);
    assert!(app.session.pins.is_empty());
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.layers.values().all(|layer| layer.selection.is_none()));
}

#[test]
fn root_escape_cancels_pending_pin_before_a_late_ready_event_and_allows_recapture() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let session = app.start_capture_request();
    app.accept_capture(session, Ok(vec![fixtures::snapshot()]), None, &ctx);
    let rect = geometry::PixelRect {
        x: 96,
        y: 0,
        width: 192,
        height: 120,
    };
    app.selection_action(session, 0, overlay::Action::Select(rect), &ctx);
    let pixels = Arc::downgrade(&app.session.pins[&1].content.bitmap().pixels);
    let mut cancelled = ctx.run_ui(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ui| eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest()),
    );
    cancelled.textures_delta.clear();
    assert!(cancelled.platform_output.commands.is_empty());
    assert!(app.session.pins.is_empty());
    assert!(
        pixels.upgrade().is_none(),
        "cancellation releases the cropped pixels"
    );
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.layers.values().all(|layer| layer.selection.is_none()));

    let next = app.start_capture_request();
    app.accept_capture(next, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.selection_action(next, 0, overlay::Action::Select(rect), &ctx);
    let output = acknowledge_pin_frame(&mut app, &ctx, 1);
    assert!(
        matches!(app.phase, Phase::Selecting(PinSelection { id, pending_pin: Some(2) }) if id == next)
    );
    assert!(BrowserSession::install(&ctx).image().is_none());
    assert!(!output.viewport_commands.contains_key(&pin_id(1)));
    let expected = app.session.pins[&2].content.bitmap().pixels.clone();
    let output = acknowledge_pin_frame(&mut app, &ctx, 2);
    assert_demo_image(&ctx, &output.platform_output, &expected);
    assert!(matches!(app.phase, Phase::Idle));
}

#[test]
fn tray_capture_can_start_from_logic_after_an_idle_escape() {
    let ctx = egui::Context::default();
    let mut app = app();
    let input = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        }],
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
    });
    output.textures_delta.clear();
    app.sender.send(Event::Tray(tray::Action::Capture)).unwrap();
    for _ in 0..2 {
        let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        assert!(!matches!(app.phase, Phase::Idle));
    }
    assert!(BrowserSession::install(&ctx).image().is_none());
}

#[test]
fn native_image_size_and_origin_are_taken_from_each_viewports_observed_bounds() {
    for scale in [1.0, 1.5, 2.0] {
        for zoom in [1.0, 1.25] {
            let ctx = egui::Context::default();
            ctx.set_embed_viewports(false);
            ctx.set_zoom_factor(zoom);
            let mut app = app();
            let session = app.start_capture_request();
            let mut snapshot = fixtures::snapshot();
            snapshot.display.scale = scale;
            app.accept_capture(session, Ok(vec![snapshot]), None, &ctx);
            app.selection_action(
                session,
                0,
                overlay::Action::Select(geometry::PixelRect {
                    x: 97,
                    y: 61,
                    width: 193,
                    height: 121,
                }),
                &ctx,
            );
            let texture = app.session.pins[&1].content.bitmap().texture.id();
            let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
            setup.textures_delta.clear();
            let paint = setup.viewport_output[&pin_id(1)]
                .viewport_ui_cb
                .as_ref()
                .expect("callback");
            let actual =
                egui::Rect::from_min_size(egui::pos2(-500.0, 31.0), egui::vec2(243.0, 157.0));
            let mut input = egui::RawInput {
                viewport_id: pin_id(1),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, actual.size())),
                ..Default::default()
            };
            input.viewports.insert(
                pin_id(1),
                egui::ViewportInfo {
                    native_pixels_per_point: Some(scale),
                    inner_rect: Some(actual),
                    outer_rect: Some(actual),
                    ..Default::default()
                },
            );
            let mut output = ctx.run_ui(input, |ui| paint(ui));
            output.textures_delta.clear();
            let image = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Mesh(mesh) if mesh.texture_id == texture => {
                        Some(mesh.calc_bounds())
                    }
                    _ => None,
                })
                .expect("image");
            assert_eq!(image.min, egui::Pos2::ZERO);
            assert_eq!(image.size(), actual.size());
            assert!(
                output.viewport_output[&pin_id(1)]
                    .commands
                    .iter()
                    .all(|command| !matches!(
                        command,
                        ViewportCommand::OuterPosition(_) | ViewportCommand::InnerSize(_)
                    ))
            );
        }
    }
}

#[test]
fn native_dpi_and_keyboard_zoom_never_add_a_button_driven_image_minimum() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let session = app.start_capture_request();
    app.accept_capture(session, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.selection_action(
        session,
        0,
        overlay::Action::Select(geometry::PixelRect {
            x: 96,
            y: 60,
            width: 192,
            height: 120,
        }),
        &ctx,
    );
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    setup.textures_delta.clear();
    let paint = setup.viewport_output[&pin_id(1)]
        .viewport_ui_cb
        .as_ref()
        .expect("pin callback");
    let actual = egui::Rect::from_min_size(egui::pos2(-300.0, 31.0), egui::vec2(243.0, 157.0));
    let run = |scale, events, repeat| {
        let mut input = egui::RawInput {
            viewport_id: pin_id(1),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, actual.size())),
            events,
            ..Default::default()
        };
        input.viewports.insert(
            pin_id(1),
            egui::ViewportInfo {
                native_pixels_per_point: Some(scale),
                inner_rect: Some(actual),
                outer_rect: Some(actual),
                ..Default::default()
            },
        );
        let mut output = ctx.run_ui(input, |ui| {
            paint(ui);
            if repeat && ui.ctx().current_pass_index() == 0 {
                ui.ctx()
                    .request_discard("repeat image pass after DPI or zoom changes");
            }
        });
        output.textures_delta.clear();
        assert!(
            output
                .viewport_output
                .values()
                .all(|viewport| viewport.commands.iter().all(|command| !matches!(
                    command,
                    ViewportCommand::InnerSize(_)
                        | ViewportCommand::OuterPosition(_)
                        | ViewportCommand::MinInnerSize(_)
                )))
        );
        output
    };
    for scale in [1.0, 1.5, 2.0, 1.0] {
        let changed = run(scale, vec![], true);
        assert_eq!(changed.pixels_per_point, scale);
        assert_eq!(changed.platform_output.num_completed_passes, 2);
        let unchanged = run(scale, vec![], true);
        assert_eq!(unchanged.platform_output.num_completed_passes, 2);
    }

    assert!(ctx.options(|options| options.zoom_with_keyboard));
    run(
        1.0,
        vec![egui::Event::Key {
            key: egui::Key::Plus,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
        false,
    );
    let zoomed = run(1.0, vec![], true);
    assert!((ctx.zoom_factor() - 1.1).abs() < 0.001);
    assert!((zoomed.pixels_per_point - 1.1).abs() < 0.001);
    run(1.0, vec![], true);
    assert_eq!(
        app.events
            .try_iter()
            .filter(|event| matches!(event, Event::PinFrameDrawn(1)))
            .count(),
        1
    );
    let mut copied = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.handle_event(
            Event::Pin(
                PinAction::TransferImage { id: 1, cut: false },
                Default::default(),
            ),
            ui.ctx(),
        )
    });
    copied.textures_delta.clear();
    assert_demo_image(&ctx, &copied.platform_output, &original);
}

#[test]
fn pin_window_is_created_at_the_selection_origin_without_changing_root() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let id = app.start_capture_request();
    let snapshot = fixtures::snapshot();
    let rect = geometry::PixelRect {
        x: 96,
        y: 60,
        width: 192,
        height: 120,
    };
    let placement = geometry::pin_placement(
        rect,
        snapshot.pixel_size(),
        snapshot.display.position(),
        snapshot.display.logical_size(),
    );
    let screen = egui::Rect::from_min_size(
        snapshot.display.position().into(),
        snapshot.display.logical_size().into(),
    );
    let initial = pin::initial_image_rect(placement, screen, 1.0);
    app.accept_capture(id, Ok(vec![snapshot]), None, &ctx);
    #[cfg(target_os = "windows")]
    prepare_capture_layers(&mut app, &ctx);
    app.selection_action(id, 0, overlay::Action::Select(rect), &ctx);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.show_pins(ui.ctx());
    });
    output.textures_delta.clear();
    let pin = output
        .viewport_output
        .get(&ViewportId::from_hash_of(("pin", 1_u64)))
        .expect("native pin");
    assert_eq!(pin.builder.position, Some(initial.min));
    assert_eq!(pin.builder.inner_size, Some(initial.size()));
    assert_eq!(pin.builder.resizable, Some(true));
    assert!(pin.builder.min_inner_size.is_none());
    assert_eq!(pin.builder.has_shadow, Some(true));
    assert!(
        output.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .all(|command| matches!(
                command,
                ViewportCommand::SetTheme(_) | ViewportCommand::RequestPaintWhileHidden
            )),
        "unexpected root commands: {:?}",
        output.viewport_output[&ViewportId::ROOT].commands
    );
}

#[test]
fn pin_maximization_policy_is_stable_across_lock_changes_and_preserves_resize() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let mut previous = None::<egui::ViewportBuilder>;
    for locked in [false, true, false] {
        app.set_pin_locked(1, locked, &ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
        output.textures_delta.clear();
        let builder = &output.viewport_output[&pin_id(1)].builder;
        assert_eq!(
            builder.maximize_button,
            cfg!(target_os = "windows").then_some(false)
        );
        assert_eq!(
            builder.resizable,
            Some(cfg!(target_os = "macos") || !locked)
        );
        if let Some(previous) = &mut previous {
            assert!(
                !previous.patch(builder.clone()).1,
                "locking must not recreate the pin"
            );
        } else {
            previous = Some(builder.clone());
        }
        assert!(
            output.viewport_output[&ViewportId::ROOT]
                .builder
                .maximize_button
                .is_none()
        );
    }
}

#[test]
fn narrow_capture_keeps_its_display_size_and_text_density() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let session = app.start_capture_request();
    let snapshot = fixtures::snapshot();
    let rect = geometry::PixelRect {
        x: 180,
        y: 120,
        width: 24,
        height: 240,
    };
    let expected = geometry::pin_placement(
        rect,
        snapshot.pixel_size(),
        snapshot.display.position(),
        snapshot.display.logical_size(),
    );
    app.accept_capture(session, Ok(vec![snapshot]), None, &ctx);
    app.selection_action(session, 0, overlay::Action::Select(rect), &ctx);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    output.textures_delta.clear();
    let builder = &output.viewport_output[&pin_id(1)].builder;
    let shown = builder.inner_size.expect("native image size");
    assert!(
        (shown - egui::Vec2::from(expected.size)).length() < 0.001,
        "controls must adapt to the image, not enlarge it: selected={:?}, shown={shown:?}",
        expected.size,
    );
    assert!(builder.min_inner_size.is_none());
    assert_eq!(
        app.session.pins[&1].content.bitmap().pixels.resolution(),
        [24, 240]
    );
}

#[cfg(target_os = "macos")]
#[test]
fn retina_overlay_canonicalizes_odd_pixels_before_copy_and_initial_placement() {
    for zoom in [1.0, 1.25, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.set_zoom_factor(zoom);
        let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
        warmup.textures_delta.clear();
        let mut app = app();
        let session = app.start_capture_request();
        let snapshot = Snapshot {
            windows: Arc::from([]),
            display: Display {
                id: 0,
                origin: [0.0, 0.0],
                size: [1000.0, 800.0],
                scale: 2.0,
            },
            pixels: Arc::new(ColorImage::filled([2000, 1600], egui::Color32::WHITE)),
        };
        let source = snapshot.pixels.clone();
        app.accept_capture(session, Ok(vec![snapshot]), None, &ctx);
        let mut layers = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
        layers.textures_delta.clear();
        let paint = layers.viewport_output[&layer_id(0)]
            .viewport_ui_cb
            .as_ref()
            .expect("selection callback");
        let start = egui::pos2(100.5, 150.5) / zoom;
        let end = egui::pos2(400.5, 350.5) / zoom;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut selected = None;
        for events in [
            vec![egui::Event::PointerMoved(start)],
            vec![button(start, true)],
            vec![egui::Event::PointerMoved(end)],
            vec![button(end, false)],
        ] {
            let bounds =
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 800.0) / zoom);
            let mut input = egui::RawInput {
                viewport_id: layer_id(0),
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                layer_id(0),
                egui::ViewportInfo {
                    native_pixels_per_point: Some(2.0),
                    inner_rect: Some(bounds),
                    outer_rect: Some(bounds),
                    ..Default::default()
                },
            );
            let mut frame = ctx.run_ui(input, |ui| {
                paint(ui);
                for event in app.events.try_iter().collect::<Vec<_>>() {
                    if let Event::Selection {
                        request_id: id,
                        display_id: display,
                        action,
                    } = event
                    {
                        if let overlay::Action::Select(rect) = &action {
                            selected = Some(*rect);
                        }
                        app.selection_action(id, display, action, ui.ctx());
                    }
                }
            });
            frame.textures_delta.clear();
            assert!(frame.platform_output.commands.is_empty());
        }
        let rect = geometry::PixelRect {
            x: 200,
            y: 300,
            width: 602,
            height: 402,
        };
        assert_eq!(selected, Some(rect));
        assert_eq!(
            app.session.pins[&1].content.bitmap().pixels.resolution(),
            [602, 402]
        );
        let copied = acknowledge_pin_frame(&mut app, &ctx, 1);
        let expected = capture::crop(&source, rect).expect("canonical source crop");
        assert_demo_image(&ctx, &copied.platform_output, &expected);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
        output.textures_delta.clear();
        let builder = &output.viewport_output[&pin_id(1)].builder;
        assert!(
            (builder.position.expect("initial origin") * zoom - egui::pos2(100.0, 150.0)).length()
                < 0.001,
            "overlay crop and native placement must share one canonical origin at zoom={zoom}"
        );
        assert!(
            (builder.inner_size.expect("initial size") * zoom - egui::vec2(301.0, 201.0)).length()
                < 0.001
        );
    }
}

#[test]
fn pin_builder_cancels_backend_zoom_without_enlarging_tiny_images_for_controls() {
    for scale in [1.0, 1.5, 2.0] {
        for zoom in [1.0, 1.25, 2.0] {
            for tiny in [false, true] {
                let ctx = egui::Context::default();
                ctx.set_embed_viewports(false);
                ctx.set_zoom_factor(zoom);
                let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
                warmup.textures_delta.clear();
                let mut app = app();
                let session = app.start_capture_request();
                let mut snapshot = fixtures::snapshot();
                snapshot.display.scale = scale;
                let rect = geometry::PixelRect {
                    x: 96,
                    y: 60,
                    width: if tiny { 8 } else { 480 },
                    height: if tiny { 5 } else { 300 },
                };
                let placement = geometry::pin_placement(
                    rect,
                    snapshot.pixel_size(),
                    snapshot.display.position(),
                    snapshot.display.logical_size(),
                );
                app.accept_capture(session, Ok(vec![snapshot]), None, &ctx);
                app.selection_action(session, 0, overlay::Action::Select(rect), &ctx);
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    app.show_pins(ui.ctx());
                });
                output.textures_delta.clear();
                let builder = &output.viewport_output[&pin_id(1)].builder;
                let position = builder.position.expect("initial position");
                let size = builder.inner_size.expect("initial size");
                let model = &app.session.pins[&1];
                assert!(builder.min_inner_size.is_none());
                assert_eq!(
                    model.content.bitmap().pixels.resolution(),
                    [rect.width as usize, rect.height as usize]
                );
                let unzoomed = pin::initial_image_rect(
                    placement,
                    model.window.work_areas[model.window.fallback_area]
                        / DESKTOP_UNITS.per_point(scale),
                    DESKTOP_UNITS.coordinate_ratio(scale, 1.0, scale),
                );
                assert!((position * zoom).distance(unzoomed.min) < 0.001);
                assert!((size * zoom - unzoomed.size()).length() < 0.001);
                assert!((size * zoom - egui::Vec2::from(placement.size)).length() < 0.001);
            }
        }
    }
}

#[test]
fn changing_zoom_keeps_existing_pin_builder_and_paints_only_observed_native_geometry() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    ctx.set_zoom_factor(1.25);
    let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
    warmup.textures_delta.clear();
    let mut app = app();
    let session = app.start_capture_request();
    app.accept_capture(session, Ok(vec![fixtures::snapshot()]), None, &ctx);
    app.selection_action(
        session,
        0,
        overlay::Action::Select(geometry::PixelRect {
            x: 96,
            y: 60,
            width: 480,
            height: 300,
        }),
        &ctx,
    );
    let texture = app.session.pins[&1].content.bitmap().texture.id();
    let mut initial = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    initial.textures_delta.clear();
    let initial_builder = initial.viewport_output[&pin_id(1)].builder.clone();
    ctx.set_zoom_factor(2.0);
    let mut changed = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    changed.textures_delta.clear();
    let builder = &changed.viewport_output[&pin_id(1)].builder;
    assert_eq!(builder.position, initial_builder.position);
    assert_eq!(builder.inner_size, initial_builder.inner_size);
    assert!(builder.min_inner_size.is_none());
    let paint = changed.viewport_output[&pin_id(1)]
        .viewport_ui_cb
        .as_ref()
        .expect("pin callback");
    let actual = egui::Rect::from_min_size(egui::pos2(-300.0, 31.0), egui::vec2(243.0, 157.0));
    let mut input = egui::RawInput {
        viewport_id: pin_id(1),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, actual.size())),
        ..Default::default()
    };
    input.viewports.insert(
        pin_id(1),
        egui::ViewportInfo {
            inner_rect: Some(actual),
            outer_rect: Some(actual),
            ..Default::default()
        },
    );
    let mut output = ctx.run_ui(input, |ui| {
        paint(ui);
        if ui.ctx().current_pass_index() == 0 {
            ui.ctx()
                .request_discard("repeat changed-zoom native image pass");
        }
    });
    output.textures_delta.clear();
    let painted = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh.calc_bounds()),
        _ => None,
    });
    assert_eq!(
        painted,
        Some(egui::Rect::from_min_size(egui::Pos2::ZERO, actual.size()))
    );
    assert!(
        output
            .viewport_output
            .values()
            .all(|viewport| viewport.commands.iter().all(|command| !matches!(
                command,
                ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
            )))
    );
}

fn tiny_pin_app(ctx: &egui::Context) -> Snip2Pin {
    let mut app = app();
    let session = app.start_capture_request();
    app.accept_capture(session, Ok(vec![fixtures::snapshot()]), None, ctx);
    app.selection_action(
        session,
        0,
        overlay::Action::Select(geometry::PixelRect {
            x: 12,
            y: 18,
            width: 3,
            height: 5,
        }),
        ctx,
    );
    app.reset_capture(ctx);
    let mut selected = ctx.run_ui(egui::RawInput::default(), |_| {});
    selected.textures_delta.clear();
    app
}

fn test_hint_bounds() -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(120.0, 20.0), egui::vec2(360.0, 36.0))
}

#[test]
fn unlock_notice_uses_the_pointed_display_layer_without_focus_or_capture() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.layers.clear();
    for display in [
        Display {
            id: 1,
            origin: [-1600.0, 0.0],
            size: [1600.0, 900.0],
            scale: 2.0,
        },
        Display {
            id: 2,
            origin: [0.0, -200.0],
            size: [2560.0, 1440.0],
            scale: 1.25,
        },
    ] {
        app.layers.insert(
            display.id,
            Layer {
                applied_ratio: Arc::new(AtomicU32::new(1.0_f32.to_bits())),
                ..Layer::idle(display, 0)
            },
        );
    }
    app.toggle_pin_lock(1, &ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let initial = app.session.pins[&1].window.initial;
    for (point, target) in [
        (Some([-600.0, 100.0]), Some(1)),
        (Some([900.0, 600.0]), Some(2)),
        (None, None),
    ] {
        app.show_unlock_hint(1, point, &ctx);
        assert!(app.layer_presentation.as_ref().unwrap().until.is_none());
        let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
        setup.textures_delta.clear();
        for (&id, layer) in &app.layers {
            if cfg!(target_os = "linux") && target.is_some_and(|target| id != target) {
                assert!(!setup.viewport_output.contains_key(&layer_id(id)));
                continue;
            }
            let viewport = &setup.viewport_output[&layer_id(id)];
            assert_eq!(viewport.builder.mouse_passthrough, Some(true));
            assert_eq!(viewport.builder.active, Some(false));
            if !cfg!(target_os = "macos") {
                assert_eq!(viewport.builder.visible, Some(false));
            }
            let paint = viewport
                .viewport_ui_cb
                .as_ref()
                .expect("existing screen layer");
            let size = egui::Vec2::from(layer.display.logical_size());
            let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut input = egui::RawInput {
                viewport_id: layer_id(id),
                screen_rect: Some(bounds),
                ..Default::default()
            };
            input.viewports.insert(
                layer_id(id),
                egui::ViewportInfo {
                    native_pixels_per_point: Some(layer.display.scale),
                    inner_rect: Some(bounds),
                    ..Default::default()
                },
            );
            let mut output = ctx.run_ui(input, |ui| paint(ui));
            output.textures_delta.clear();
            let text = ui::screen_hint::unlock_text(&ctx);
            let shape = output.shapes.iter().find(|shape| matches!(&shape.shape, egui::Shape::Text(text_shape) if text_shape.galley.text() == text));
            assert_eq!(shape.is_some(), target.is_none_or(|target| target == id));
            if let Some(shape) = shape {
                assert!(
                    shape
                        .clip_rect
                        .contains_rect(shape.shape.visual_bounding_rect())
                );
            }
            assert!(output.platform_output.commands.is_empty());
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
        let drawn = app
            .events
            .try_iter()
            .filter(|event| matches!(event, Event::Layer(_, LayerReport::Measured(..))))
            .collect::<Vec<_>>();
        assert_eq!(
            drawn.len(),
            app.layer_presentation.as_ref().unwrap().areas.len()
        );
        for event in drawn {
            app.handle_event(event, &ctx);
        }
        let hint = app.layer_presentation.as_ref().unwrap();
        assert_eq!(hint.ready.len(), hint.areas.len());
        assert_eq!(hint.until.is_some(), !cfg!(target_os = "windows"));
    }
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.layers.values().all(|layer| layer.selection.is_none()));
    assert_eq!(initial, app.session.pins[&1].window.initial);
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    app.unlock_pins(&ctx);
    assert!(app.layer_presentation.is_none());
    app.toggle_pin_lock(1, &ctx);
    app.show_unlock_hint(1, Some([900.0, 600.0]), &ctx);
    app.layer_presentation
        .as_mut()
        .expect("active reminder")
        .until = Some(Instant::now());
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest())
    });
    assert!(
        app.layer_presentation.is_none(),
        "scheduled repaint expires the notice without polling"
    );
}

#[test]
fn notice_presentation_ignores_stale_duplicate_and_unknown_display_frames() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    app.show_unlock_hint(1, None, &ctx);
    let stale = app.layer_presentation.as_ref().unwrap().raised.clone();
    app.clear_layer_presentation(&ctx);
    app.show_unlock_hint(1, None, &ctx);
    let current = app.layer_presentation.as_ref().unwrap().raised.clone();
    assert!(
        stale.load(Ordering::Acquire),
        "cancelled callbacks cannot prepare opacity"
    );
    for (hint, display) in [(stale, 0), (current.clone(), u32::MAX)] {
        app.handle_event(
            Event::Layer(hint, LayerReport::Measured(display, test_hint_bounds())),
            &ctx,
        );
        let waiting = app.layer_presentation.as_ref().unwrap();
        assert!(waiting.until.is_none());
        assert!(waiting.ready.is_empty());
    }
    let drawn = || {
        Event::Layer(
            current.clone(),
            LayerReport::Measured(0, test_hint_bounds()),
        )
    };
    app.handle_event(drawn(), &ctx);
    if cfg!(target_os = "windows") {
        app.handle_event(Event::Layer(current.clone(), LayerReport::Visible(0)), &ctx);
    }
    let deadline = app.layer_presentation.as_ref().unwrap().until.unwrap();
    app.handle_event(drawn(), &ctx);
    assert_eq!(
        app.layer_presentation.as_ref().unwrap().until,
        Some(deadline)
    );
    app.unlock_pins(&ctx);
    app.handle_event(drawn(), &ctx);
    assert!(app.layer_presentation.is_none());
}

#[test]
fn deferred_locked_drag_refreshes_after_hold_and_drops_blocked_presses() {
    for blocker in ["none", "menu", "recording"] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        app.home_visible = false;
        app.toggle_pin_lock(1, &ctx);
        let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
        setup.textures_delta.clear();
        let paint = setup.viewport_output[&pin_id(1)]
            .viewport_ui_cb
            .as_ref()
            .unwrap();
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 180.0));
        let origin = bounds.center();
        for frame in 0..4 {
            if frame == 1 {
                if blocker == "menu" {
                    ui::pin::MenuInput::open(&ctx, 1, None);
                }
                if blocker == "recording" {
                    app.session.launcher.recording.start();
                    app.session.launcher.recording.sync_input(&ctx);
                }
            }
            if frame == 2 {
                ui::pin::MenuInput::close(&ctx);
                app.session.launcher.recording.cancel();
                app.session.launcher.recording.sync_input(&ctx);
            }
            let events = match frame {
                0 => vec![egui::Event::PointerMoved(origin)],
                1 => vec![egui::Event::PointerButton {
                    pos: origin,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
                2 => vec![],
                _ => vec![egui::Event::PointerMoved(origin + egui::vec2(30.0, 0.0))],
            };
            let mut input = egui::RawInput {
                viewport_id: pin_id(1),
                screen_rect: Some(bounds),
                time: Some(frame as f64),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                pin_id(1),
                egui::ViewportInfo {
                    native_pixels_per_point: Some(1.0),
                    inner_rect: Some(bounds),
                    focused: Some(true),
                    ..Default::default()
                },
            );
            let mut output = ctx.run_ui(input, |ui| paint(ui));
            output.textures_delta.clear();
            let pending: Vec<_> = app.events.try_iter().collect();
            let count = pending
                .iter()
                .filter(|event| matches!(event, Event::Pin(PinAction::UnlockHint(1), _)))
                .count();
            assert_eq!(
                count,
                usize::from(blocker == "none" && (frame == 1 || frame == 3)),
                "{blocker}, frame={frame}"
            );
            for event in pending {
                app.handle_event(event, &ctx);
            }
            if frame == 2 && blocker == "none" {
                // Simulate the initial notice's scheduled one-second expiry.
                app.layer_presentation.as_mut().unwrap().until = Some(Instant::now());
                let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
                    eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
                });
                assert!(app.layer_presentation.is_none());
            }
            if frame == 3 {
                assert_eq!(app.layer_presentation.is_some(), blocker == "none");
            }
        }
    }
}

#[test]
fn repeating_a_hint_reuses_preparation_and_refreshes_the_visible_deadline() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    app.show_unlock_hint(1, None, &ctx);
    let generation = app.layer_presentation.as_ref().unwrap().raised.clone();
    app.show_unlock_hint(1, None, &ctx);
    assert!(Arc::ptr_eq(
        &generation,
        &app.layer_presentation.as_ref().unwrap().raised
    ));
    assert!(app.layer_presentation.as_ref().unwrap().until.is_none());
    app.layer_presentation.as_mut().unwrap().until = Some(Instant::now());
    app.show_unlock_hint(1, None, &ctx);
    let current = app.layer_presentation.as_ref().unwrap();
    assert!(Arc::ptr_eq(&generation, &current.raised));
    assert!(current.until.unwrap() > Instant::now());
    app.layer_presentation.as_mut().unwrap().until = Some(Instant::now());
    app.sender
        .send(Event::Pin(PinAction::UnlockHint(1), Default::default()))
        .unwrap();
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    let current = app.layer_presentation.as_ref().unwrap();
    assert!(
        Arc::ptr_eq(&generation, &current.raised),
        "queued movement refreshes before expiry conceals the layer"
    );
    let deadline = current.until;
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert_eq!(
        app.layer_presentation.as_ref().unwrap().until,
        deadline,
        "idle logic cannot extend the notice"
    );
    app.layer_presentation.as_mut().unwrap().until = Some(Instant::now());
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(app.layer_presentation.is_none());
}

#[test]
fn notice_logic_only_start_publishes_the_callback_before_child_paint() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.home_visible = false;
    app.toggle_pin_lock(1, &ctx);
    let mut old = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    old.textures_delta.clear();
    app.sender
        .send(Event::Pin(PinAction::UnlockHint(1), Default::default()))
        .unwrap();
    let logic = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(
        logic.viewport_commands[&ViewportId::ROOT]
            .contains(&ViewportCommand::RequestPaintWhileHidden)
    );
    assert!(
        !logic
            .viewport_commands
            .get(&layer_id(0))
            .is_some_and(|commands| commands.contains(&ViewportCommand::RequestPaintWhileHidden))
    );
    let size = egui::Vec2::from(app.layers[&0].display.logical_size());
    let paint = |callback: &Arc<egui::DeferredViewportUiCallback>| {
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let mut input = egui::RawInput {
            viewport_id: layer_id(0),
            screen_rect: Some(bounds),
            ..Default::default()
        };
        input.viewports.insert(
            layer_id(0),
            egui::ViewportInfo {
                native_pixels_per_point: Some(1.0),
                inner_rect: Some(bounds),
                ..Default::default()
            },
        );
        let mut output = ctx.run_ui(input, |ui| callback(ui));
        output.textures_delta.clear();
        output
    };
    if let Some(idle) = old.viewport_output.get(&layer_id(0)) {
        let _ = paint(idle.viewport_ui_cb.as_ref().unwrap());
    }
    assert!(
        app.events
            .try_iter()
            .all(|event| !matches!(event, Event::Layer(_, LayerReport::Measured(..))))
    );
    assert!(app.layer_presentation.as_ref().unwrap().until.is_none());
    let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::logic(&mut app, ui.ctx(), &mut frame);
        eframe::App::ui(&mut app, ui, &mut frame);
    });
    full.textures_delta.clear();
    assert!(
        full.viewport_output[&layer_id(0)]
            .commands
            .contains(&ViewportCommand::RequestPaintWhileHidden)
    );
    assert!(!app.layers[&0].paint_pending);
    let frame = paint(
        full.viewport_output[&layer_id(0)]
            .viewport_ui_cb
            .as_ref()
            .unwrap(),
    );
    let text = ui::screen_hint::unlock_text(&ctx);
    assert!(frame.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text_shape) if text_shape.galley.text() == text
    )));
    let shown = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(
        shown.viewport_commands[&ViewportId::ROOT]
            .contains(&ViewportCommand::RequestPaintWhileHidden)
    );
    assert_eq!(
        app.layer_presentation.as_ref().unwrap().until.is_some(),
        !cfg!(target_os = "windows")
    );
    assert!(!app.home_visible);
    assert!(
        app.layers[&0].paint_pending,
        "revealing needs a presented frame"
    );
    assert!(
        !shown
            .viewport_commands
            .get(&layer_id(0))
            .is_some_and(|commands| commands.contains(&ViewportCommand::RequestPaintWhileHidden)),
        "publish the visible callback before requesting its paint"
    );
    let mut revealed = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::logic(&mut app, ui.ctx(), &mut frame);
        eframe::App::ui(&mut app, ui, &mut frame);
    });
    revealed.textures_delta.clear();
    let viewport = &revealed.viewport_output[&layer_id(0)];
    assert_eq!(viewport.builder.visible, Some(true));
    assert!(
        viewport
            .commands
            .contains(&ViewportCommand::RequestPaintWhileHidden)
    );
    let frame = paint(viewport.viewport_ui_cb.as_ref().unwrap());
    assert!(frame.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text_shape) if text_shape.galley.text() == text
    )));
    assert!(!app.layers[&0].paint_pending);
    let visible_frames: Vec<_> = app.events.try_iter().collect();
    assert!(
        visible_frames
            .iter()
            .all(|event| !matches!(event, Event::Layer(_, LayerReport::Measured(..))))
    );
    assert_eq!(
        visible_frames
            .iter()
            .filter(|event| matches!(event, Event::Layer(_, LayerReport::Visible(..))))
            .count(),
        usize::from(cfg!(target_os = "windows"))
    );
    for event in visible_frames {
        app.handle_event(event, &ctx);
    }
    assert!(app.layer_presentation.as_ref().unwrap().until.is_some());
    let hint = app.layer_presentation.as_ref().unwrap().raised.clone();
    app.handle_event(
        Event::Layer(hint, LayerReport::Measured(0, test_hint_bounds())),
        &ctx,
    );
    assert!(
        !app.layers[&0].paint_pending,
        "duplicate acknowledgements do not repaint"
    );
    app.clear_layer_presentation(&ctx);
    let mut cleared = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::logic(&mut app, ui.ctx(), &mut frame);
        eframe::App::ui(&mut app, ui, &mut frame);
    });
    cleared.textures_delta.clear();
    if cfg!(target_os = "linux") {
        assert!(!cleared.viewport_output.contains_key(&layer_id(0)));
        return;
    }
    assert!(
        cleared.viewport_output[&layer_id(0)]
            .commands
            .contains(&ViewportCommand::RequestPaintWhileHidden)
    );
    let frame = paint(
        cleared.viewport_output[&layer_id(0)]
            .viewport_ui_cb
            .as_ref()
            .unwrap(),
    );
    assert!(!frame.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text_shape) if text_shape.galley.text() == text
    )));
    assert!(!app.layers[&0].paint_pending);
}

#[test]
fn notice_errors_only_terminate_their_own_generation() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    app.show_unlock_hint(1, None, &ctx);
    let stale = app.layer_presentation.as_ref().unwrap().raised.clone();
    app.clear_layer_presentation(&ctx);
    app.show_unlock_hint(1, None, &ctx);
    let current = app.layer_presentation.as_ref().unwrap().raised.clone();
    app.handle_event(
        Event::Layer(stale, LayerReport::Failed("prepare failed".into())),
        &ctx,
    );
    assert!(Arc::ptr_eq(
        &app.layer_presentation.as_ref().unwrap().raised,
        &current
    ));
    app.handle_event(
        Event::Layer(
            current.clone(),
            LayerReport::Failed("prepare failed".into()),
        ),
        &ctx,
    );
    assert!(app.layer_presentation.is_none());
    app.handle_event(
        Event::Layer(
            current.clone(),
            LayerReport::Measured(0, test_hint_bounds()),
        ),
        &ctx,
    );
    app.handle_event(Event::Layer(current, LayerReport::Visible(0)), &ctx);
    assert!(app.layer_presentation.is_none());
}

#[cfg(target_os = "windows")]
#[test]
fn notice_reveals_only_after_every_visible_display_frame() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    app.show_unlock_hint(1, None, &ctx);
    let hint = app.layer_presentation.as_ref().unwrap().raised.clone();
    let area = app.layer_presentation.as_ref().unwrap().areas[&0];
    app.layer_presentation
        .as_mut()
        .unwrap()
        .areas
        .insert(1, area);
    let visible = |display| Event::Layer(hint.clone(), LayerReport::Visible(display));
    app.handle_event(visible(0), &ctx);
    assert!(
        app.layer_presentation
            .as_ref()
            .unwrap()
            .visible_ready
            .is_empty()
    );
    for display in [0, 1] {
        app.handle_event(
            Event::Layer(
                hint.clone(),
                LayerReport::Measured(display, test_hint_bounds()),
            ),
            &ctx,
        );
    }
    for display in [u32::MAX, 0, 0] {
        app.handle_event(visible(display), &ctx);
        assert!(app.layer_presentation.as_ref().unwrap().until.is_none());
    }
    app.handle_event(visible(1), &ctx);
    let deadline = app.layer_presentation.as_ref().unwrap().until.unwrap();
    app.handle_event(visible(1), &ctx);
    assert_eq!(
        app.layer_presentation.as_ref().unwrap().until,
        Some(deadline)
    );
    app.show_unlock_hint(1, None, &ctx);
    app.handle_event(visible(0), &ctx);
    assert!(
        app.layer_presentation
            .as_ref()
            .unwrap()
            .visible_ready
            .is_empty()
    );
}

#[cfg(target_os = "windows")]
#[test]
fn passive_notice_maps_only_its_measured_panel_and_hides_without_expanding() {
    for zoom in [1.0, 1.5, 2.0] {
        for native_scale in [1.0, 1.5, 2.0] {
            let ctx = egui::Context::default();
            ctx.set_embed_viewports(false);
            ctx.set_zoom_factor(zoom);
            let mut app = tiny_pin_app(&ctx);
            app.layers.get_mut(&0).unwrap().display.origin = [-800.0, 0.0];
            app.toggle_pin_lock(1, &ctx);
            app.show_unlock_hint(1, None, &ctx);
            let work =
                egui::Rect::from_min_size(egui::pos2(-728.0, 40.0), egui::vec2(700.0, 480.0));
            *app.layer_presentation
                .as_mut()
                .unwrap()
                .areas
                .get_mut(&0)
                .unwrap() = work;
            let input = || {
                let mut input = egui::RawInput::default();
                input.viewports.insert(
                    layer_id(0),
                    egui::ViewportInfo {
                        native_pixels_per_point: Some(native_scale),
                        ..Default::default()
                    },
                );
                input
            };
            let ratio = app.layers[&0].display.scale / (native_scale * ctx.zoom_factor());
            let expected_size = egui::Vec2::from(app.layers[&0].display.logical_size()) * ratio;
            let frames = render_retained_layer(input(), expected_size);
            let mut pending = ctx.run_ui(input(), |ui| {
                app.show_layers(ui.ctx());
                app.paint_pending_layers(ui.ctx());
            });
            pending.textures_delta.clear();
            let viewport = &pending.viewport_output[&layer_id(0)];
            assert!(viewport.builder.position.is_none());
            assert!(viewport.builder.inner_size.is_none());
            let tolerance = expected_size.max_elem() * f32::EPSILON * 4.0;
            assert_eq!(viewport.builder.visible, Some(false));
            assert!(
                viewport
                    .commands
                    .contains(&ViewportCommand::RequestPaintWhileHidden)
            );
            let mut native_builder = viewport.builder.clone();
            let measured = frames.try_recv().unwrap();
            for event in app.events.try_iter().collect::<Vec<_>>() {
                app.handle_event(event, &ctx);
            }
            let panel = app.layer_presentation.as_ref().unwrap().ready[&0];
            assert!(work.contains_rect(panel));
            assert!(panel.height() < work.height() / 2.0);
            let mut ready = ctx.run_ui(input(), |ui| app.show_layers(ui.ctx()));
            ready.textures_delta.clear();
            let ready_viewport = &ready.viewport_output[&layer_id(0)];
            assert_eq!(ready_viewport.builder.position, Some(panel.min * ratio));
            let panel_size = panel.size() * ratio;
            assert!(
                (ready_viewport.builder.inner_size.unwrap() - panel_size).length() <= tolerance
            );
            let (commands, recreate) = native_builder.patch(ready_viewport.builder.clone());
            assert!(!recreate);
            assert!(commands.contains(&ViewportCommand::Visible(true)));
            assert!(
                app.events.try_recv().is_err(),
                "revealed before panel resize"
            );
            let presented = paint_mapped_layer(&ctx, input(), ready_viewport);
            for event in app.events.try_iter().collect::<Vec<_>>() {
                app.handle_event(event, &ctx);
            }
            let text_rows = |output: &egui::FullOutput| {
                output
                    .shapes
                    .iter()
                    .find_map(|shape| {
                        if let egui::Shape::Text(text) = &shape.shape {
                            Some(text.galley.rows.len())
                        } else {
                            None
                        }
                    })
                    .expect("complete notice")
            };
            assert_eq!(text_rows(&measured), text_rows(&presented));
            let client = egui::Rect::from_min_size(egui::Pos2::ZERO, panel_size);
            for shape in &presented.shapes {
                assert!(
                    client
                        .expand(0.001)
                        .contains_rect(shape.shape.visual_bounding_rect())
                );
            }
            let generation = app.layer_presentation.as_ref().unwrap().raised.clone();
            app.show_unlock_hint(1, None, &ctx);
            let mut refreshed = ctx.run_ui(input(), |ui| app.show_layers(ui.ctx()));
            refreshed.textures_delta.clear();
            assert!(Arc::ptr_eq(
                &generation,
                &app.layer_presentation.as_ref().unwrap().raised
            ));
            let (commands, recreate) =
                native_builder.patch(refreshed.viewport_output[&layer_id(0)].builder.clone());
            assert!(!recreate);
            assert!(
                commands.is_empty(),
                "refresh keeps the visible panel mapped"
            );

            // A genuinely new notice still prepares while hidden, preserving
            // the previous panel bounds until its own measurement is ready.
            app.clear_layer_presentation(&ctx);
            app.show_unlock_hint(1, None, &ctx);
            *app.layer_presentation
                .as_mut()
                .unwrap()
                .areas
                .get_mut(&0)
                .unwrap() = work;
            let mut repeated = ctx.run_ui(input(), |ui| app.show_layers(ui.ctx()));
            repeated.textures_delta.clear();
            let repeated_viewport = &repeated.viewport_output[&layer_id(0)];
            let (commands, recreate) = native_builder.patch(repeated_viewport.builder.clone());
            assert!(!recreate);
            assert_eq!(
                commands,
                [ViewportCommand::Visible(false)],
                "hide without expanding the previous visible panel"
            );
            let measured_again = frames.try_recv().unwrap();
            assert_eq!(text_rows(&measured_again), text_rows(&measured));
            for event in app.events.try_iter().collect::<Vec<_>>() {
                app.handle_event(event, &ctx);
            }
            assert_eq!(app.layer_presentation.as_ref().unwrap().ready[&0], panel);
            let mut ready_again = ctx.run_ui(input(), |ui| app.show_layers(ui.ctx()));
            ready_again.textures_delta.clear();
            let (commands, recreate) =
                native_builder.patch(ready_again.viewport_output[&layer_id(0)].builder.clone());
            assert!(!recreate);
            assert_eq!(commands, [ViewportCommand::Visible(true)]);
            app.clear_layer_presentation(&ctx);
            let mut idle = ctx.run_ui(input(), |ui| app.show_layers(ui.ctx()));
            idle.textures_delta.clear();
            let (commands, recreate) =
                native_builder.patch(idle.viewport_output[&layer_id(0)].builder.clone());
            assert!(!recreate);
            assert_eq!(commands, [ViewportCommand::Visible(false)]);
            assert_eq!(native_builder.position, Some(panel.min * ratio));
            assert!((native_builder.inner_size.unwrap() - panel_size).length() <= tolerance);
            let request = app.start_capture_request();
            app.accept_capture(request, Ok(vec![fixtures::snapshot()]), None, &ctx);
            let mut capture = ctx.run_ui(input(), |ui| app.show_layers(ui.ctx()));
            capture.textures_delta.clear();
            let bounds = egui::Rect::from_min_size(
                app.layers[&0].display.position().into(),
                app.layers[&0].display.logical_size().into(),
            );
            let builder = &capture.viewport_output[&layer_id(0)].builder;
            assert_eq!(builder.position, Some(bounds.min * ratio));
            assert!((builder.inner_size.unwrap() - bounds.size() * ratio).length() <= tolerance);
            assert!(
                !native_builder.patch(builder.clone()).1,
                "reuse the capture HWND"
            );
        }
    }
}

fn duplicate_first_test_pin(app: &mut Snip2Pin) -> u64 {
    let pin = &app.session.pins[&1];
    let content = pin::PinContent::new(pin.content.bitmap().clone());
    let initial = pin.window.initial;
    let scale = pin.window.display_scale;
    let area = pin.window.fallback_area;
    let work_areas = pin.window.work_areas.clone();
    app.session.pins.create(|id| {
        Pin::new(
            content,
            NativeWindow::new(id, initial, scale, area, work_areas),
        )
    })
}

fn add_second_test_pin(app: &mut Snip2Pin) {
    let second = duplicate_first_test_pin(app);
    for id in [1, second] {
        app.session.pins[&id]
            .window
            .first_frame_drawn
            .store(true, Ordering::Release);
    }
}

#[test]
fn unlock_all_is_idempotent_and_preserves_images_and_geometry() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    add_second_test_pin(&mut app);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let initial = app.session.pins[&1].window.initial;
    app.toggle_pin_lock(1, &ctx);
    app.toggle_pin_lock(2, &ctx);
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::UnlockPins, ctx);
        app.tray_action(tray::Action::UnlockPins, ctx);
    });
    assert_eq!(app.session.pins.len(), 2);
    assert!(app.session.pins.values().all(|pin| !pin.locked()));
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    assert_eq!(initial, app.session.pins[&1].window.initial);
    for commands in output.viewport_commands.values() {
        assert!(commands.iter().all(|command| !matches!(
            command,
            ViewportCommand::InnerSize(_)
                | ViewportCommand::OuterPosition(_)
                | ViewportCommand::Close
                | ViewportCommand::Focus
        )));
    }
}

#[test]
fn recovery_key_in_a_legacy_capture_binding_never_starts_capture() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.session.launcher.preferences.binding = Binding::unlock_all(ctx.os());
    app.toggle_pin_lock(1, &ctx);
    let raw = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::L,
            physical_key: Some(egui::Key::L),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                alt: true,
                shift: true,
                ctrl: !cfg!(target_os = "macos"),
                mac_cmd: cfg!(target_os = "macos"),
                command: true,
            },
        }],
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw, |ui| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::logic(&mut app, ui.ctx(), &mut frame);
        eframe::App::ui(&mut app, ui, &mut frame);
    });
    output.textures_delta.clear();
    assert!(matches!(app.phase, Phase::Idle));
    assert!(!app.session.pins[&1].locked());
}

#[test]
fn lock_state_guards_queued_close_events_and_close_all_until_explicit_unlock() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    add_second_test_pin(&mut app);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let initial = app.session.pins[&1].window.initial;
    app.sender
        .send(Event::Pin(PinAction::ClosePin(1), Default::default()))
        .expect("queued before lock");
    let locked = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.toggle_pin_lock(1, ctx)
    });
    assert!(app.session.pins[&1].locked());
    #[cfg(not(target_os = "macos"))]
    assert!(locked.viewport_commands[&pin_id(1)].contains(&ViewportCommand::Resizable(false)));
    #[cfg(target_os = "macos")]
    assert!(
        !locked
            .viewport_commands
            .get(&pin_id(1))
            .is_some_and(|commands| commands
                .iter()
                .any(|command| matches!(command, ViewportCommand::Resizable(_))))
    );
    let guarded = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        app.tray_action(
            tray::Action::Pin {
                id: 1,
                command: snip2pin::pin::MenuCommand::Close,
            },
            ctx,
        );
        app.close_pin(1, ctx);
        app.tray_action(tray::Action::ClosePins, ctx);
    });
    assert_eq!(app.session.pins.keys().copied().collect::<Vec<_>>(), [1]);
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    assert_eq!(app.session.pins[&1].window.initial, initial);
    assert!(
        !guarded
            .viewport_commands
            .get(&pin_id(1))
            .is_some_and(|commands| commands.contains(&ViewportCommand::Close))
    );
    assert!(guarded.viewport_commands[&pin_id(2)].contains(&ViewportCommand::Close));
    let unlocked = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.toggle_pin_lock(1, ctx)
    });
    assert!(!app.session.pins[&1].locked());
    #[cfg(not(target_os = "macos"))]
    assert!(unlocked.viewport_commands[&pin_id(1)].contains(&ViewportCommand::Resizable(true)));
    #[cfg(target_os = "macos")]
    assert!(
        !unlocked
            .viewport_commands
            .get(&pin_id(1))
            .is_some_and(|commands| commands
                .iter()
                .any(|command| matches!(command, ViewportCommand::Resizable(_))))
    );
    let closed = ctx.run_logic(&egui::RawInput::default(), |ctx| app.close_pins(ctx));
    assert!(app.session.pins.is_empty());
    assert!(closed.viewport_commands[&pin_id(1)].contains(&ViewportCommand::Close));
}

#[test]
fn locating_a_locked_pin_preserves_original_and_geometry() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let initial = app.session.pins[&1].window.initial;
    let texture = app.session.pins[&1].content.bitmap().texture.id();
    let selected = ctx.run_logic(&egui::RawInput::default(), |ctx| app.select_pin(1, ctx));
    assert!(app.session.pins[&1].locked());
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    assert_eq!(app.session.pins[&1].window.initial, initial);
    assert_eq!(app.session.pins[&1].content.bitmap().texture.id(), texture);
    assert!(
        selected
            .viewport_commands
            .values()
            .flatten()
            .all(|command| !matches!(
                command,
                ViewportCommand::Focus
                    | ViewportCommand::Visible(_)
                    | ViewportCommand::Minimized(_)
                    | ViewportCommand::OuterPosition(_)
                    | ViewportCommand::InnerSize(_)
            )),
        "list activation uses the platform adapter without rewriting geometry"
    );
    let count = app.session.pins.len();
    app.select_pin(999, &ctx);
    assert_eq!(
        app.session.pins.len(),
        count,
        "stale list entries cannot change pins"
    );
}

#[test]
fn pin_highlight_tracks_only_native_focus_and_does_not_expire() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let app = tiny_pin_app(&ctx);
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    setup.textures_delta.clear();
    let paint = setup.viewport_output[&pin_id(1)]
        .viewport_ui_cb
        .as_ref()
        .expect("pin UI");
    for (time, focused, root_focused, scale) in [
        (1.0, Some(true), false, 1.0),
        (1000.0, Some(true), false, 2.0),
        (1001.0, Some(true), true, 2.0),
        (1002.0, Some(false), true, 2.0),
        (1003.0, None, false, 1.5),
    ] {
        let mut input = egui::RawInput {
            viewport_id: pin_id(1),
            time: Some(time),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(100.0, 60.0),
            )),
            ..Default::default()
        };
        input.viewports.insert(
            pin_id(1),
            egui::ViewportInfo {
                focused,
                native_pixels_per_point: Some(scale),
                ..Default::default()
            },
        );
        input.viewports.entry(ViewportId::ROOT).or_default().focused = Some(root_focused);
        let mut output = ctx.run_ui(input, |ui| paint(ui));
        output.textures_delta.clear();
        let highlighted = output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == ui::style::PIN.highlight && rect.stroke.width == ui::style::PIN.highlight_stroke_pixels / scale)
        });
        assert_eq!(highlighted, focused == Some(true));
        assert!(
            output
                .viewport_output
                .values()
                .all(|viewport| viewport.commands.iter().all(|command| !matches!(
                    command,
                    ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
                )))
        );
    }
}

#[test]
fn explicit_zoom_uses_observed_dpi_and_preserves_source_and_initial_geometry() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    ctx.set_zoom_factor(2.0);
    let mut app = tiny_pin_app(&ctx);
    let initial = app.session.pins[&1].window.initial;
    let pixels = app.session.pins[&1].content.bitmap().pixels.clone();
    let texture = app.session.pins[&1].content.bitmap().texture.id();
    for (command, expected) in [
        (pin::Zoom::In, egui::vec2(101.0, 60.6)),
        (pin::Zoom::Out, egui::vec2(99.0099, 59.40594)),
        (pin::Zoom::Scale(1.25), egui::vec2(125.0, 75.0)),
        (pin::Zoom::Scale(0.8), egui::vec2(80.0, 48.0)),
        (pin::Zoom::Original, egui::vec2(0.75, 1.25)),
    ] {
        let mut input = egui::RawInput::default();
        input.viewports.insert(
            pin_id(1),
            egui::ViewportInfo {
                inner_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(-100.0, 37.0),
                    egui::vec2(100.0, 60.0),
                )),
                native_pixels_per_point: Some(2.0),
                ..Default::default()
            },
        );
        let output = ctx.run_logic(&input, |ctx| {
            app.zoom_pin(1, &[command], PinObservation::None, ctx)
        });
        assert!(
            matches!(output.viewport_commands[&pin_id(1)].as_slice(), [ViewportCommand::InnerSize(size)] if (*size - expected).abs().max_elem() < 0.0001)
        );
    }
    assert_eq!(app.session.pins[&1].window.initial, initial);
    assert!(Arc::ptr_eq(
        &pixels,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    assert_eq!(app.session.pins[&1].content.bitmap().texture.id(), texture);
    let mut input = egui::RawInput::default();
    input.viewports.insert(
        pin_id(1),
        egui::ViewportInfo {
            native_pixels_per_point: Some(2.0),
            ..Default::default()
        },
    );
    let output = ctx.run_logic(&input, |ctx| {
        app.zoom_pin(1, &[pin::Zoom::Original], PinObservation::None, ctx)
    });
    assert_eq!(
        output.viewport_commands[&pin_id(1)],
        [ViewportCommand::InnerSize(egui::vec2(0.75, 1.25))]
    );
    let absent = ctx.run_logic(&input, |ctx| {
        app.zoom_pin(1, &[pin::Zoom::In], PinObservation::None, ctx)
    });
    assert!(
        !absent.viewport_commands.contains_key(&pin_id(1)),
        "missing observed size must not fall back to initial geometry"
    );
    app.session.pins[&1].content.set_locked(true);
    app.sender
        .send(Event::Pin(
            PinAction::Zoom(1, vec![pin::Zoom::In]),
            PinObservation::ContentSize(ObservedSize {
                content_size: egui::vec2(200.0, 120.0),
                native_pixels_per_point: 2.0,
            }),
        ))
        .expect("queued zoom");
    let locked = ctx.run_logic(&input, |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        app.tray_action(
            tray::Action::Pin {
                id: 1,
                command: snip2pin::pin::MenuCommand::RestoreSize,
            },
            ctx,
        );
    });
    assert!(
        locked
            .viewport_commands
            .values()
            .flatten()
            .all(|command| !matches!(
                command,
                ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
            ))
    );
}

#[test]
fn queued_zoom_keys_accumulate_in_order_and_request_one_native_size() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let original = Arc::new(ColorImage::filled([200, 120], egui::Color32::BLACK));
    app.session.pins.get_mut(&1).expect("pin").content =
        pin::PinContent::new(pin::PinBitmap::upload(&ctx, 1, original.clone()));
    for (commands, expected) in [
        (
            vec![pin::Zoom::In, pin::Zoom::In],
            egui::vec2(408.04, 244.824),
        ),
        (
            vec![pin::Zoom::In, pin::Zoom::Out],
            egui::vec2(400.0, 240.0),
        ),
        (
            vec![pin::Zoom::Original, pin::Zoom::In],
            egui::vec2(202.0, 121.2),
        ),
    ] {
        app.sender
            .send(Event::Pin(
                PinAction::Zoom(1, commands),
                PinObservation::ContentSize(ObservedSize {
                    content_size: egui::vec2(400.0, 240.0),
                    native_pixels_per_point: 1.0,
                }),
            ))
            .expect("zoom keys");
        let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        let sizes = output.viewport_commands[&pin_id(1)]
            .iter()
            .filter_map(|command| match command {
                ViewportCommand::InnerSize(size) => Some(*size),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(matches!(sizes.as_slice(), [size] if (*size - expected).abs().max_elem() < 0.0001));
        assert!(Arc::ptr_eq(
            &original,
            &app.session.pins[&1].content.bitmap().pixels
        ));
        assert!(
            output.viewport_commands[&pin_id(1)]
                .iter()
                .all(|command| !matches!(command, ViewportCommand::OuterPosition(_)))
        );
    }
}

#[test]
fn keyboard_movement_uses_observed_outer_origin_and_respects_locks() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    ctx.set_zoom_factor(2.0);
    let mut app = tiny_pin_app(&ctx);
    let initial = app.session.pins[&1].window.initial;
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let mut input = egui::RawInput::default();
    input.viewports.insert(
        pin_id(1),
        egui::ViewportInfo {
            outer_rect: Some(egui::Rect::from_min_size(
                egui::pos2(-50.0, 18.5),
                egui::vec2(40.0, 20.0),
            )),
            inner_rect: Some(egui::Rect::from_min_size(
                egui::pos2(500.0, 500.0),
                egui::vec2(30.0, 10.0),
            )),
            native_pixels_per_point: Some(2.0),
            ..Default::default()
        },
    );
    let output = ctx.run_logic(&input, |ctx| {
        app.move_pin(1, [2, -3], PinObservation::None, ctx)
    });
    let step = if cfg!(target_os = "macos") { 1.0 } else { 0.5 };
    assert_eq!(
        output.viewport_commands[&pin_id(1)],
        [ViewportCommand::OuterPosition(egui::pos2(
            (-100.0 + 2.0 * step) / 2.0,
            (37.0 - 3.0 * step) / 2.0
        ))]
    );
    assert_eq!(app.session.pins[&1].window.initial, initial);
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    input
        .viewports
        .get_mut(&pin_id(1))
        .expect("viewport")
        .outer_rect = None;
    let absent = ctx.run_logic(&input, |ctx| {
        app.move_pin(1, [1, 0], PinObservation::None, ctx)
    });
    assert!(
        !absent.viewport_commands.contains_key(&pin_id(1)),
        "do not guess a native outer origin from content or initial geometry"
    );
    app.sender
        .send(Event::Pin(
            PinAction::Move(1, [1, 0]),
            PinObservation::OuterPosition(ObservedPosition {
                outer_origin: egui::pos2(-100.0, 37.0),
                native_pixels_per_point: 2.0,
            }),
        ))
        .expect("queued before lock");
    app.session.pins[&1].content.set_locked(true);
    let locked = ctx.run_logic(&input, |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest())
    });
    assert!(
        locked
            .viewport_commands
            .values()
            .flatten()
            .all(|command| !matches!(
                command,
                ViewportCommand::OuterPosition(_) | ViewportCommand::InnerSize(_)
            ))
    );
}

#[test]
fn pin_dpi_and_ui_zoom_never_impose_an_application_minimum_size() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    ctx.set_zoom_factor(1.25);
    let app = tiny_pin_app(&ctx);
    let initial = app.session.pins[&1].window.initial;
    for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
        let mut input = egui::RawInput::default();
        input.viewports.insert(
            pin_id(1),
            egui::ViewportInfo {
                native_pixels_per_point: Some(scale),
                ..Default::default()
            },
        );
        let mut output = ctx.run_ui(input, |ui| app.show_pins(ui.ctx()));
        output.textures_delta.clear();
        let viewport = &output.viewport_output[&pin_id(1)];
        assert!(viewport.builder.min_inner_size.is_none());
        assert_eq!(viewport.builder.position, Some(initial.min));
        assert_eq!(viewport.builder.inner_size, Some(initial.size()));
        assert!(viewport.commands.iter().all(|command| !matches!(
            command,
            ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
        )));
    }
}

fn home_frame(
    app: &mut Snip2Pin,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    paint_home(
        app,
        ctx,
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500.0, 600.0),
            )),
            events,
            ..Default::default()
        },
    )
}

fn paint_home(app: &mut Snip2Pin, ctx: &egui::Context, input: egui::RawInput) -> egui::FullOutput {
    let mut output = ctx.run_ui(input, |ui| {
        // App::logic declares live pin viewports before painting home.
        app.show_pins(ui.ctx());
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    });
    output.textures_delta.clear();
    output
}

#[test]
fn xwayland_home_hint_expires_without_a_leave_and_recovers_while_inactive() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    platform::viewport_tooltip::configure_xwayland(&ctx);
    let mut app = app();
    let mut paint = |time, focused, events| {
        let input = egui::RawInput {
            time: Some(time),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(390.0, 640.0),
            )),
            focused,
            events,
            ..Default::default()
        };
        let output = paint_home(&mut app, &ctx, input);
        assert_eq!(
            output.viewport_output.len(),
            1,
            "no window above native Wayland clients"
        );
        ctx.viewport(|v| !v.prev_pass.tooltips.widget_tooltips.is_empty())
    };
    let hover = |x| vec![egui::Event::PointerMoved(egui::pos2(x, 150.0))];
    paint(0.0, true, vec![]);
    paint(0.1, true, hover(195.0));
    assert!(paint(1.0, true, vec![]));
    assert!(!paint(1.1, false, vec![egui::Event::WindowFocused(false)]));
    assert!(!paint(2.0, false, hover(195.0)));
    paint(2.1, false, hover(196.0));
    assert!(paint(3.0, false, vec![]));
    assert!(!paint(9.0, false, vec![]));
    paint(9.1, false, hover(197.0));
    assert!(paint(10.0, false, vec![]));
    assert!(ui::tooltip::begin_capture(&ctx));
    assert!(!paint(10.1, false, vec![]));
}

#[test]
fn shortcut_dismisses_home_hint_before_readback_and_waits_for_a_new_hover() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    ctx.global_style_mut(|style| {
        style.interaction.tooltip_delay = 0.0;
        style.interaction.show_tooltips_only_when_still = false;
    });
    let mut app = app();
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(390.0, 640.0));
    platform::viewport_tooltip::configure_x11(&ctx, || Arc::from([rect]));
    let mut input = egui::RawInput {
        screen_rect: Some(rect),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .inner_rect = Some(rect);
    let paint = |app: &mut Snip2Pin, events| {
        paint_home(
            app,
            &ctx,
            egui::RawInput {
                events,
                ..input.clone()
            },
        )
        .viewport_output
    };
    let hover = egui::Event::PointerMoved(egui::pos2(195.0, 150.0));
    paint(&mut app, vec![]);
    paint(&mut app, vec![hover.clone()]);
    let output = paint(&mut app, vec![]);
    let (&hint, _) = output
        .iter()
        .find(|(_, v)| v.builder.window_type == Some(egui::X11WindowType::Tooltip))
        .expect("the capture button has a floating hint");

    // A shortcut can be delivered without a UI pass or a PointerGone.
    let mut hidden = input.clone();
    hidden.viewports.insert(hint, egui::ViewportInfo::default());
    hidden
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .occluded = Some(true);
    queue_shortcut(
        app.session.launcher.preferences.binding.0.id(),
        &app.sender,
        &ctx,
    );
    let output = ctx.run_logic(&hidden, |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(app.phase.active());
    assert!(
        output
            .viewport_commands
            .get(&hint)
            .is_some_and(|commands| commands.contains(&ViewportCommand::Visible(false)))
    );
    assert!(
        app.capture_worker.is_none(),
        "hide the hint before reading pixels"
    );
    assert!(!paint(&mut app, vec![hover.clone()]).contains_key(&hint));
    // Replay a movement from the capture layer while the home is covered.
    let mut overlay = egui::RawInput {
        viewport_id: layer_id(0),
        events: vec![egui::Event::PointerMoved(egui::pos2(277.0, 190.0))],
        ..input.clone()
    };
    overlay.viewports.entry(layer_id(0)).or_default().inner_rect =
        Some(rect.translate(egui::vec2(-80.0, -40.0)));
    let _ = ctx.run_ui(overlay, |_| {});
    app.cancel_capture(&ctx);
    // The read queued by the shortcut must be harmless after cancellation.
    let _ = ctx.run_logic(&input, |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(app.capture_worker.is_none());
    assert!(!paint(&mut app, vec![]).contains_key(&hint));
    // Uncovering the window can replay the same position, even after a leave.
    let hover = egui::Event::PointerMoved(egui::pos2(197.0, 150.0));
    for events in [
        vec![hover.clone()],
        vec![egui::Event::PointerGone],
        vec![hover.clone()],
        vec![],
    ] {
        assert!(!paint(&mut app, events).contains_key(&hint));
    }
    let moved = egui::Event::PointerMoved(egui::pos2(196.0, 150.0));
    assert!(paint(&mut app, vec![moved]).contains_key(&hint));
    assert!(paint(&mut app, vec![hover]).contains_key(&hint));
}

#[test]
fn queued_shortcuts_from_a_cancelled_recording_cannot_act_or_complete_a_new_recording() {
    for (recovery, restart) in [(false, false), (true, false), (false, true), (true, true)] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        app.toggle_pin_lock(1, &ctx);
        ctx.run_ui(Default::default(), |ui| {
            app.session.launcher.recording.toggle(ui.ctx())
        })
        .textures_delta
        .clear();
        // Arrives after root logic drained the channel, before UI cancellation.
        queue_shortcut(
            if recovery {
                Binding::unlock_all(ctx.os()).0.id()
            } else {
                app.session.launcher.preferences.binding.0.id()
            },
            &app.sender,
            &ctx,
        );
        let _ = home_frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.session.launcher.recording.active());
        if restart {
            app.session.launcher.recording.toggle(&ctx);
        }
        let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        assert!(
            matches!(app.phase, Phase::Idle),
            "cancelled recording must not capture"
        );
        assert!(
            app.session.pins[&1].locked(),
            "cancelled recording must not unlock"
        );
        assert_eq!(app.session.launcher.recording.active(), restart);
        assert!(app.session.launcher.recording.feedback().is_none());
        app.reset_capture(&ctx);
    }
}

#[test]
fn registered_shortcut_callback_completes_recording_without_a_key_event() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let _ = home_frame(&mut app, &ctx, vec![]);
    let previous = app.session.launcher.preferences;
    let directory = tempfile::tempdir().expect("settings write tripwire");
    app.config_path = Some(directory.path().to_owned());
    app.session.launcher.recording.toggle(&ctx);
    queue_shortcut(previous.binding.0.id(), &app.sender, &ctx);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
        eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest());
    });
    output.textures_delta.clear();
    assert!(
        !app.session.launcher.recording.active(),
        "the registered shortcut must finish recording"
    );
    assert_eq!(
        app.session.launcher.recording.feedback(),
        Some(Ok(&Text::ShortcutConfirmed.into()))
    );
    assert_eq!(app.session.launcher.preferences, previous);
    assert!(matches!(app.phase, Phase::Idle));
    assert!(output.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == Locale::Chinese.text(Text::ShortcutConfirmed))
    }), "confirmation must be painted, not only stored");
}

fn default_capture_key() -> egui::Event {
    let primary = if egui::os::OperatingSystem::from_target_os().is_mac() {
        egui::Modifiers::MAC_CMD
    } else {
        egui::Modifiers::CTRL
    };
    egui::Event::Key {
        key: egui::Key::Num2,
        physical_key: Some(egui::Key::Num2),
        pressed: true,
        repeat: false,
        modifiers: primary | egui::Modifiers::SHIFT,
    }
}

#[test]
fn duplicate_global_and_ordinary_shortcut_input_confirms_without_capturing() {
    for global_first in [false, true] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = app();
        let _ = home_frame(&mut app, &ctx, vec![]);
        ctx.run_ui(Default::default(), |ui| {
            app.session.launcher.recording.toggle(ui.ctx())
        })
        .textures_delta
        .clear();
        let id = app.session.launcher.preferences.binding.0.id();
        queue_shortcut(id, &app.sender, &ctx);
        queue_shortcut(id, &app.sender, &ctx);
        let input = egui::RawInput {
            events: vec![default_capture_key()],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            if global_first {
                eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
            }
            eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest());
        });
        output.textures_delta.clear();
        assert!(!app.session.launcher.recording.active());
        let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            // An expired suppression period must not change ownership of queued input.
            app.suppress_shortcut_until = Instant::now();
            eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        assert!(!app.session.launcher.recording.active());
        assert_eq!(
            app.session.launcher.recording.feedback(),
            Some(Ok(&Text::ShortcutConfirmed.into()))
        );
        assert!(matches!(app.phase, Phase::Idle));
    }
}

#[test]
fn global_shortcuts_outside_recording_capture_and_unlock_but_ignore_obsolete_ids() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    let id = app.session.launcher.preferences.binding.0.id();
    queue_shortcut(id.wrapping_add(1), &app.sender, &ctx);
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.session.pins[&1].locked());
    queue_shortcut(Binding::unlock_all(ctx.os()).0.id(), &app.sender, &ctx);
    queue_shortcut(id, &app.sender, &ctx);
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(!app.session.pins[&1].locked());
    assert!(matches!(app.phase, Phase::Reading(_)));
    app.reset_capture(&ctx);
}

#[test]
fn registered_recovery_shortcut_reports_reserved_input_even_without_its_key_event() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    app.session.launcher.recording.toggle(&ctx);
    queue_shortcut(Binding::unlock_all(ctx.os()).0.id(), &app.sender, &ctx);
    let modifiers = egui::Modifiers::SHIFT
        | egui::Modifiers::ALT
        | if cfg!(target_os = "macos") {
            egui::Modifiers::MAC_CMD
        } else {
            egui::Modifiers::CTRL
        };
    let mut output = ctx.run_ui(
        egui::RawInput {
            events: vec![egui::Event::ModifiersChanged(modifiers)],
            ..Default::default()
        },
        |ui| {
            eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
            eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest());
        },
    );
    output.textures_delta.clear();
    assert!(app.session.launcher.recording.active());
    assert_eq!(
        app.session.launcher.recording.feedback(),
        Some(Err(&Text::ReservedUnlockShortcut.into()))
    );
    assert!(app.session.pins[&1].locked());
    assert!(matches!(app.phase, Phase::Idle));
}

#[test]
fn recording_the_current_shortcut_succeeds_without_writing_settings() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    let _ = home_frame(&mut app, &ctx, vec![]);
    let original = app.session.launcher.preferences;
    let directory = tempfile::tempdir().expect("settings write tripwire");
    app.config_path = Some(directory.path().to_owned());
    app.session.launcher.recording.start();
    let _ = home_frame(&mut app, &ctx, vec![default_capture_key()]);
    assert!(!app.session.launcher.recording.active());
    assert_eq!(app.session.launcher.preferences, original);
    assert_eq!(
        app.session.launcher.recording.feedback(),
        Some(Ok(&Text::ShortcutConfirmed.into()))
    );
    assert!(
        directory
            .path()
            .read_dir()
            .expect("settings untouched")
            .next()
            .is_none()
    );
    assert!(matches!(app.phase, Phase::Idle));
}

#[test]
fn shortcut_recording_shows_held_modifiers_and_keeps_failures_next_to_the_control() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    app.session.launcher.preferences.language = Language::English;
    let _ = home_frame(&mut app, &ctx, vec![]);
    let previous = app.session.launcher.preferences.binding;
    let directory = tempfile::tempdir().expect("isolated save failure");
    app.config_path = Some(directory.path().to_owned());
    app.session.message = Some(Text::NoDisplays.into());
    app.session.launcher.recording.start();
    let event = |key, physical_key, modifiers, pressed| egui::Event::Key {
        key,
        physical_key: Some(physical_key),
        modifiers,
        pressed,
        repeat: false,
    };
    let frame = |app: &mut Snip2Pin, modifiers, events: Vec<egui::Event>| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320.0, 360.0),
                )),
                events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                    .chain(events)
                    .collect(),
                ..Default::default()
            },
            |ui| {
                app.show_pins(ui.ctx());
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
                if ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("recording owns every pass");
                }
            },
        );
        output.textures_delta.clear();
        output
    };
    let ctrl = egui::Modifiers::CTRL;
    let held = frame(
        &mut app,
        ctrl,
        vec![event(
            egui::Key::ControlLeft,
            egui::Key::ControlLeft,
            ctrl,
            true,
        )],
    );
    assert!(app.session.launcher.recording.active());
    assert!(app.session.launcher.recording.feedback().is_none());
    assert_eq!(app.session.launcher.preferences.binding, previous);
    assert!(held.shapes.iter().any(
        |shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Ctrl")
    ));
    let modifiers = ctrl | egui::Modifiers::SHIFT;
    let held = frame(
        &mut app,
        modifiers,
        vec![event(
            egui::Key::ShiftLeft,
            egui::Key::ShiftLeft,
            modifiers,
            true,
        )],
    );
    assert!(held.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Ctrl + Shift")));
    let failed = frame(
        &mut app,
        modifiers,
        vec![event(egui::Key::A, egui::Key::Q, modifiers, true)],
    );
    assert!(!app.session.launcher.recording.active());
    assert_eq!(
        app.session.launcher.preferences.binding, previous,
        "failed save keeps the old shortcut"
    );
    assert_eq!(
        app.session.message,
        Some(Text::NoDisplays.into()),
        "shortcut feedback cannot replace unrelated messages"
    );
    let message = app
        .session
        .launcher
        .recording
        .feedback()
        .expect("inline save feedback")
        .expect_err("saving to the test directory must fail")
        .render(Locale::English);
    let label = failed
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == message => {
                Some((text.visual_bounding_rect(), shape.clip_rect))
            }
            _ => None,
        })
        .expect("save failure is drawn beside the shortcut");
    assert!(label.1.intersects(label.0));
    assert!(matches!(app.phase, Phase::Idle));
    app.session.launcher.recording.start();
    let _ = frame(
        &mut app,
        egui::Modifiers::NONE,
        vec![event(
            egui::Key::Escape,
            egui::Key::Escape,
            egui::Modifiers::NONE,
            true,
        )],
    );
    assert!(!app.session.launcher.recording.active());
    assert_eq!(app.session.launcher.preferences.binding, previous);
    assert!(app.session.launcher.recording.feedback().is_none());
}

#[test]
fn recording_the_reserved_shortcut_cannot_unlock_pins_through_native_logic() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.session.pins[&1].content.set_locked(true);
    app.session.launcher.recording.start();
    let modifiers = if cfg!(target_os = "macos") {
        egui::Modifiers::MAC_CMD | egui::Modifiers::ALT | egui::Modifiers::SHIFT
    } else {
        egui::Modifiers::CTRL | egui::Modifiers::ALT | egui::Modifiers::SHIFT
    };
    let tap = || {
        [true, false].map(|pressed| egui::Event::Key {
            key: egui::Key::L,
            physical_key: Some(egui::Key::L),
            pressed,
            repeat: false,
            modifiers,
        })
    };
    let mut output = ctx.run_ui(
        egui::RawInput {
            events: tap().into(),
            ..Default::default()
        },
        |ui| {
            app.session.launcher.recording.sync_input(ui.ctx());
            queue_shortcut(Binding::unlock_all(ctx.os()).0.id(), &app.sender, ui.ctx());
            dispatch_pin(PinAction::UnlockAll, &app.sender, ui.ctx());
            eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
            eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest());
        },
    );
    output.textures_delta.clear();
    assert!(app.session.pins[&1].locked());
    assert_eq!(
        app.session.launcher.recording.feedback(),
        Some(Err(&Text::ReservedUnlockShortcut.into()))
    );
    app.session.launcher.recording.cancel();
    let mut output = ctx.run_ui(
        egui::RawInput {
            events: tap().into(),
            ..Default::default()
        },
        |ui| {
            eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
        },
    );
    output.textures_delta.clear();
    assert!(
        !app.session.pins[&1].locked(),
        "normal recovery still works after recording"
    );
}

#[test]
#[cfg(target_os = "macos")]
fn macos_background_startup_waits_for_system_theme_before_overriding_the_bundle_icon() {
    let ctx = egui::Context::default();
    let mut app = app();
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| app.update_icon(ctx));
    assert!(
        app.session.launcher.icon_texture().is_none(),
        "unknown system theme must not briefly select the light icon"
    );
    assert!(app.icon_data.is_none());
    let mut output = ctx.run_ui(
        egui::RawInput {
            system_theme: Some(egui::Theme::Dark),
            ..Default::default()
        },
        |ui| app.update_icon(ui.ctx()),
    );
    output.textures_delta.clear();
    use snip2pin::icon::{Variant, WINDOW_SIZE, render};
    assert_eq!(
        app.icon_data.unwrap().rgba,
        render(Variant::Metal, WINDOW_SIZE).unwrap().into_raw()
    );
}

#[test]
fn editing_pin_names_preserves_identity_originals_and_geometry_when_other_rows_close() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    add_second_test_pin(&mut app);
    app.toggle_pin_lock(1, &ctx);
    let pixels = app.session.pins[&1].content.bitmap().pixels.clone();
    let initial = app.session.pins[&1].window.initial;
    let texture = app.session.pins[&1].content.bitmap().texture.id();
    let _ = home_frame(&mut app, &ctx, vec![]);
    let output = home_frame(&mut app, &ctx, vec![]);
    let point = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.text() == Text::PinLabel.with(1).render(Locale::Chinese) =>
            {
                Some(
                    shape
                        .shape
                        .visual_bounding_rect()
                        .intersect(shape.clip_rect)
                        .center(),
                )
            }
            _ => None,
        })
        .expect("editable pin name");
    let _ = home_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(point)]);
    for pressed in [true, false, true, false] {
        let _ = home_frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
    let output = home_frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("参考 Reference".into())],
    );
    assert_eq!(app.session.pins[&1].content.name, "参考 Reference");
    assert!(app.session.pins[&2].content.name.is_empty());
    assert!(ctx.egui_wants_keyboard_input());
    let editor = ctx.memory(|memory| memory.focused()).expect("name editor");
    assert!(egui::text_edit::TextEditState::load(&ctx, editor).is_some());
    assert!(output.platform_output.commands.is_empty());
    app.close_pin(2, &ctx);
    let _ = home_frame(&mut app, &ctx, vec![egui::Event::Text(" 2".into())]);
    assert_eq!(app.session.pins[&1].content.name, "参考 Reference 2");
    assert!(app.session.pins[&1].locked());
    assert!(Arc::ptr_eq(
        &pixels,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    assert_eq!(app.session.pins[&1].window.initial, initial);
    assert_eq!(app.session.pins[&1].content.bitmap().texture.id(), texture);
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.capture_worker.is_none());
    app.close_pin(1, &ctx);
    assert!(egui::text_edit::TextEditState::load(&ctx, editor).is_some());
    app.toggle_pin_lock(1, &ctx);
    app.close_pin(1, &ctx);
    assert!(egui::text_edit::TextEditState::load(&ctx, editor).is_none());
    assert_ne!(ctx.memory(|memory| memory.focused()), Some(editor));
}

#[test]
fn quitting_with_locked_pins_requires_confirmation_and_cancel_preserves_every_pin() {
    for (confirm, close_home) in [(false, false), (true, false), (false, true), (true, true)] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        add_second_test_pin(&mut app);
        app.toggle_pin_lock(1, &ctx);
        // Store only a command description. This test never spawns a process.
        *app.relaunch.lock().expect("pending relaunch") =
            Some(std::process::Command::new("generated-relaunch-fixture"));
        let original = Arc::downgrade(&app.session.pins[&1].content.bitmap().pixels);
        let requested = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            if close_home {
                assert!(
                    app.tray.is_none(),
                    "exercise closing home without a tray backend"
                );
                app.close_home(ctx);
            } else {
                app.tray_action(tray::Action::Quit, ctx);
            }
        });
        assert!(app.quit_confirmation.is_some());
        assert!(
            matches!(
                app.quit_confirmation
                    .as_ref()
                    .expect("pending quit")
                    .presentation,
                QuitPresentation::Fallback
            ),
            "demo must retain its generated GUI confirmation without opening a native dialog"
        );
        assert!(!app.exiting);
        assert_eq!(app.session.pins.len(), 2);
        let root_commands = &requested.viewport_commands[&ViewportId::ROOT];
        assert_eq!(
            root_commands.contains(&ViewportCommand::CancelClose),
            close_home
        );
        assert!(
            root_commands.contains(&ViewportCommand::WindowLevel(
                egui::WindowLevel::AlwaysOnTop
            )),
            "quit confirmation must be visible above locked pins"
        );
        assert!(
            requested
                .viewport_commands
                .values()
                .flatten()
                .all(|command| *command != ViewportCommand::Close)
        );
        let _ = home_frame(&mut app, &ctx, vec![]);
        let output = home_frame(&mut app, &ctx, vec![]);
        let key = if confirm {
            Text::QuitConfirm
        } else {
            Text::Cancel
        };
        let point = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == Locale::Chinese.text(key) => {
                    Some(shape.shape.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("confirmation has an actionable button");
        let _ = home_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(point)]);
        let event = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = home_frame(&mut app, &ctx, vec![event(true)]);
        let clicked = home_frame(&mut app, &ctx, vec![event(false)]);
        assert!(app.quit_confirmation.is_none());
        assert_eq!(app.exiting, confirm);
        assert_eq!(
            app.relaunch.lock().expect("pending relaunch").is_some(),
            confirm,
            "cancel must discard a pending restart; confirmed quit preserves it for the host"
        );
        if confirm {
            assert!(app.session.pins.is_empty());
            assert!(
                original.upgrade().is_none(),
                "confirmed quit must release all in-memory originals"
            );
            for id in [pin_id(1), pin_id(2), ViewportId::ROOT] {
                assert!(
                    clicked.viewport_output[&id]
                        .commands
                        .contains(&ViewportCommand::Close)
                );
            }
        } else {
            assert_eq!(app.session.pins.len(), 2);
            assert!(app.session.pins[&1].locked());
            assert!(original.upgrade().is_some());
            assert!(
                clicked.viewport_output[&ViewportId::ROOT]
                    .commands
                    .contains(&ViewportCommand::WindowLevel(egui::WindowLevel::Normal)),
                "cancel must restore Home's normal level"
            );
            assert!(
                clicked
                    .viewport_output
                    .values()
                    .flat_map(|output| &output.commands)
                    .all(|command| *command != ViewportCommand::Close)
            );
        }
    }
}

#[test]
fn closing_home_without_a_tray_or_locked_pins_quits_and_releases_images() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    add_second_test_pin(&mut app);
    let original = Arc::downgrade(&app.session.pins[&1].content.bitmap().pixels);
    assert!(app.tray.is_none());
    assert!(app.session.pins.values().all(|pin| !pin.locked()));
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| app.close_home(ctx));
    assert!(app.exiting);
    assert!(app.quit_confirmation.is_none());
    assert!(app.session.pins.is_empty());
    assert!(original.upgrade().is_none());
    for id in [pin_id(1), pin_id(2), ViewportId::ROOT] {
        assert!(output.viewport_commands[&id].contains(&ViewportCommand::Close));
    }
    let root_commands = &output.viewport_commands[&ViewportId::ROOT];
    assert!(!root_commands.contains(&ViewportCommand::CancelClose));
    assert!(!root_commands.contains(&ViewportCommand::WindowLevel(
        egui::WindowLevel::AlwaysOnTop
    )));
}

#[test]
fn asynchronous_quit_results_confirm_or_cancel_only_the_current_request() {
    for confirmed in [false, true] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        add_second_test_pin(&mut app);
        app.toggle_pin_lock(1, &ctx);
        let original = Arc::downgrade(&app.session.pins[&1].content.bitmap().pixels);
        let initial = app.session.pins[&1].window.initial;
        *app.relaunch.lock().expect("pending relaunch") =
            Some(std::process::Command::new("generated-relaunch-fixture"));
        let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            app.tray_action(tray::Action::Quit, ctx);
        });
        let id = app.quit_confirmation.as_ref().expect("pending quit").id;
        app.sender
            .send(Event::QuitDecision {
                request_id: id,
                outcome: Ok(confirmed),
            })
            .expect("asynchronous decision");
        let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        assert!(app.quit_confirmation.is_none());
        assert_eq!(app.exiting, confirmed);
        assert_eq!(
            app.relaunch.lock().expect("pending relaunch").is_some(),
            confirmed
        );
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|command| matches!(command, egui::OutputCommand::CopyImage(_))),
            "quit decisions must not write image data to the clipboard"
        );
        if confirmed {
            assert!(app.session.pins.is_empty());
            assert!(original.upgrade().is_none());
            for viewport in [pin_id(1), pin_id(2), ViewportId::ROOT] {
                assert!(output.viewport_commands[&viewport].contains(&ViewportCommand::Close));
            }
        } else {
            assert_eq!(app.session.pins.len(), 2);
            assert!(app.session.pins[&1].locked());
            assert_eq!(app.session.pins[&1].window.initial, initial);
            assert!(Arc::ptr_eq(
                &original.upgrade().expect("retained original"),
                &app.session.pins[&1].content.bitmap().pixels
            ));
            assert!(
                output
                    .viewport_commands
                    .get(&ViewportId::ROOT)
                    .is_some_and(|commands| commands
                        .contains(&ViewportCommand::WindowLevel(egui::WindowLevel::Normal)))
            );
            assert!(
                output
                    .viewport_commands
                    .values()
                    .flatten()
                    .all(|command| *command != ViewportCommand::Close)
            );
        }
    }
}

#[test]
fn repeated_quit_reuses_its_request_and_late_results_cannot_resolve_a_new_prompt() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::Quit, ctx)
    });
    let first = app.quit_confirmation.as_ref().expect("first prompt").id;
    let cancelled = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.quit_decision(first, Ok(false), ctx)
    });
    assert!(app.quit_confirmation.is_none());
    assert!(
        cancelled
            .viewport_commands
            .values()
            .flatten()
            .all(|command| *command != ViewportCommand::Close)
    );
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::Quit, ctx)
    });
    let second = app.quit_confirmation.as_ref().expect("second prompt").id;
    assert_ne!(first, second);
    let next_request = app.next_quit_request;
    let repeated = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::Quit, ctx);
        app.tray_action(tray::Action::Quit, ctx);
    });
    assert_eq!(
        app.quit_confirmation.as_ref().expect("same prompt").id,
        second
    );
    assert_eq!(app.next_quit_request, next_request);
    assert!(
        repeated.viewport_commands.is_empty(),
        "repeated quit must not reopen or refocus its prompt"
    );
    for confirmed in [true, false] {
        app.sender
            .send(Event::QuitDecision {
                request_id: first,
                outcome: Ok(confirmed),
            })
            .expect("late decision");
    }
    let stale = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert_eq!(
        app.quit_confirmation
            .as_ref()
            .expect("new prompt survives")
            .id,
        second
    );
    assert!(!app.exiting);
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    assert!(
        stale
            .viewport_commands
            .values()
            .flatten()
            .all(|command| *command != ViewportCommand::Close)
    );
}

#[test]
fn pending_quit_keeps_its_host_after_the_last_pin_is_unlocked() {
    for confirmed in [false, true] {
        let ctx = egui::Context::default();
        let mut app = tiny_pin_app(&ctx);
        app.toggle_pin_lock(1, &ctx);
        let original = Arc::downgrade(&app.session.pins[&1].content.bitmap().pixels);
        let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            app.tray_action(tray::Action::Quit, ctx);
            app.toggle_pin_lock(1, ctx);
        });
        let id = app.quit_confirmation.as_ref().expect("pending quit").id;
        assert!(app.tray.is_none());
        assert!(!app.session.pins[&1].locked());
        let output = ctx.run_logic(&egui::RawInput::default(), |ctx| app.close_home(ctx));
        assert!(
            output
                .viewport_commands
                .get(&ViewportId::ROOT)
                .is_some_and(|commands| { commands.contains(&ViewportCommand::CancelClose) }),
            "a pending confirmation must retain its host even if lock state changes"
        );
        assert!(!app.exiting);
        assert_eq!(app.quit_confirmation.as_ref().expect("same request").id, id);
        assert!(original.upgrade().is_some());
        app.quit_decision(id, Ok(confirmed), &ctx);
        assert!(app.quit_confirmation.is_none());
        assert_eq!(app.exiting, confirmed);
        assert_eq!(original.upgrade().is_none(), confirmed);
    }
}

#[test]
fn english_quit_fallback_ignores_enter_and_escape_preserves_pins() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    app.session.launcher.preferences.language = Language::English;
    app.toggle_pin_lock(1, &ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    *app.relaunch.lock().expect("pending relaunch") =
        Some(std::process::Command::new("generated-relaunch-fixture"));
    app.tray_action(tray::Action::Quit, &ctx);
    let _ = home_frame(&mut app, &ctx, vec![]);
    let output = home_frame(&mut app, &ctx, vec![]);
    for key in [
        Text::QuitLockedTitle,
        Text::QuitLockedHelp,
        Text::Cancel,
        Text::QuitConfirm,
    ] {
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == Locale::English.text(key))
        }), "missing English confirmation text: {key:?}");
    }
    for key in [egui::Key::Enter, egui::Key::Escape] {
        let _ = home_frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.exiting);
        assert_eq!(app.quit_confirmation.is_some(), key == egui::Key::Enter);
        assert!(Arc::ptr_eq(
            &original,
            &app.session.pins[&1].content.bitmap().pixels
        ));
    }
    assert!(app.relaunch.lock().expect("pending relaunch").is_none());
}

#[test]
fn confirmed_quit_ignores_a_later_capture_event_in_the_same_batch() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    app.tray_action(tray::Action::Quit, &ctx);
    let id = app.quit_confirmation.as_ref().expect("pending quit").id;
    app.sender
        .send(Event::QuitDecision {
            request_id: id,
            outcome: Ok(true),
        })
        .expect("confirm");
    queue_shortcut(
        app.session.launcher.preferences.binding.0.id(),
        &app.sender,
        &ctx,
    );
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(app.exiting);
    assert!(app.session.pins.is_empty());
    assert!(matches!(app.phase, Phase::Idle));
    assert!(
        app.capture_worker.is_none(),
        "exiting must not start capture work"
    );
}

#[test]
fn quitting_during_capture_discards_late_results_and_can_resume_after_cancel() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    let capture = app.start_capture_request();
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::Quit, ctx);
        app.accept_capture(capture, Ok(vec![fixtures::snapshot()]), None, ctx);
        app.capture_command(ctx);
    });
    assert!(matches!(app.phase, Phase::Idle));
    assert!(app.capture_worker.is_none());
    assert!(app.layers.values().all(|layer| layer.selection.is_none()));
    assert!(output.platform_output.commands.is_empty());
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    let id = app.quit_confirmation.as_ref().expect("pending quit").id;
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.quit_decision(id, Ok(false), ctx);
        app.capture_command(ctx);
    });
    assert!(!app.exiting);
    assert!(matches!(app.phase, Phase::Reading(_)));
    assert!(app.capture_worker.is_some());
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
}

#[test]
fn native_quit_without_a_host_handle_waits_one_step_then_uses_gui_fallback() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    // Set state before opting into the native presentation path. No native pin
    // adapter is called, and the test frame never owns a real host window.
    app.session.pins[&1].content.set_locked(true);
    app.test_fixtures = false;
    let frame = eframe::Frame::_new_kittest();
    assert!(
        frame.window_handle().is_err(),
        "the test must never be able to open a native dialog"
    );
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.tray_action(tray::Action::Quit, ctx)
    });
    let id = app.quit_confirmation.as_ref().expect("pending quit").id;
    assert!(matches!(
        app.quit_confirmation
            .as_ref()
            .expect("pending quit")
            .presentation,
        QuitPresentation::AwaitingHost
    ));
    for expected_ready in [true, false, false] {
        let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            app.prepare_quit_prompt(ctx, &frame)
        });
        let pending = app.quit_confirmation.as_ref().expect("pending quit");
        assert_eq!(pending.id, id);
        assert_eq!(
            matches!(pending.presentation, QuitPresentation::Ready),
            expected_ready
        );
        if !expected_ready {
            assert!(matches!(pending.presentation, QuitPresentation::Fallback));
        }
        assert!(output.viewport_commands.is_empty());
        assert!(output.platform_output.commands.is_empty());
        assert!(
            app.events.try_recv().is_err(),
            "no native callback can run without a host"
        );
        assert!(!app.exiting);
        assert!(app.session.pins.contains_key(&1));
    }
}

#[test]
fn native_quit_waits_for_a_new_host_frame_after_a_discarded_ui_pass() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    app.session.pins[&1].content.set_locked(true);
    app.test_fixtures = false;
    let frame = eframe::Frame::_new_kittest();
    assert!(frame.window_handle().is_err());
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        if ui.ctx().current_pass_index() == 0 {
            app.tray_action(tray::Action::Quit, ui.ctx());
            ui.ctx()
                .request_discard("exercise native prompt host ordering");
        }
        app.prepare_quit_prompt(ui.ctx(), &frame);
    });
    output.textures_delta.clear();
    assert_eq!(output.platform_output.num_completed_passes, 2);
    assert!(
        matches!(
            app.quit_confirmation
                .as_ref()
                .expect("pending")
                .presentation,
            QuitPresentation::Ready
        ),
        "a second pass cannot start a native prompt before host commands apply"
    );
    let mut next = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.prepare_quit_prompt(ui.ctx(), &frame);
    });
    next.textures_delta.clear();
    assert!(matches!(
        app.quit_confirmation
            .as_ref()
            .expect("fallback")
            .presentation,
        QuitPresentation::Fallback
    ));
    assert!(!app.exiting);
    assert!(app.session.pins[&1].locked());
}

#[test]
fn failed_native_quit_presentation_falls_back_without_losing_pins() {
    let ctx = egui::Context::default();
    let mut app = tiny_pin_app(&ctx);
    app.toggle_pin_lock(1, &ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    app.tray_action(tray::Action::Quit, &ctx);
    let id = app.quit_confirmation.as_ref().expect("pending").id;
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        app.quit_decision(id, Err(Text::QuitDialogUnavailable.into()), ctx);
    });
    let pending = app
        .quit_confirmation
        .as_ref()
        .expect("fallback keeps request");
    assert_eq!(pending.id, id);
    assert!(matches!(pending.presentation, QuitPresentation::Fallback));
    assert!(!app.exiting);
    assert!(Arc::ptr_eq(
        &original,
        &app.session.pins[&1].content.bitmap().pixels
    ));
    assert!(
        output
            .viewport_commands
            .values()
            .flatten()
            .all(|command| *command != ViewportCommand::Close)
    );
    app.quit_decision(id, Ok(false), &ctx);
    assert!(app.quit_confirmation.is_none());
    assert!(app.session.pins[&1].locked());
}

#[test]
#[cfg(target_os = "macos")]
fn pin_initializes_hidden_and_becomes_visible_without_a_first_paint() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let app = tiny_pin_app(&ctx);
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    setup.textures_delta.clear();
    let viewport = &setup.viewport_output[&pin_id(1)];
    assert_eq!(viewport.builder.visible, Some(false));
    let position = viewport.builder.position;
    let size = viewport.builder.inner_size.expect("initial size");
    let paint = viewport.viewport_ui_cb.as_ref().expect("pin UI");
    let mut initialized = egui::RawInput::default();
    initialized.viewports.insert(
        pin_id(1),
        egui::ViewportInfo {
            inner_rect: Some(egui::Rect::from_min_size(
                position.expect("initial position"),
                size,
            )),
            occluded: Some(true),
            ..Default::default()
        },
    );
    let mut shown = ctx.run_ui(initialized, |ui| {
        app.show_pins(ui.ctx());
        if ui.ctx().current_pass_index() == 0 {
            ui.ctx()
                .request_discard("visibility must survive a discarded root pass");
        }
    });
    shown.textures_delta.clear();
    assert!(
        !app.session.pins[&1]
            .window
            .first_frame_drawn
            .load(Ordering::Acquire)
    );
    assert_eq!(
        shown.viewport_output[&pin_id(1)]
            .commands
            .iter()
            .filter(|command| matches!(command, ViewportCommand::Visible(true)))
            .count(),
        1
    );
    let mut input = egui::RawInput {
        viewport_id: pin_id(1),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        ..Default::default()
    };
    input
        .viewports
        .insert(pin_id(1), egui::ViewportInfo::default());
    let mut painted = ctx.run_ui(input, |ui| {
        paint(ui);
        if ui.ctx().current_pass_index() == 0 {
            ui.ctx()
                .request_discard("first pin paint can run multiple passes");
        }
    });
    painted.textures_delta.clear();
    assert!(painted.shapes.iter().any(|shape|
        matches!(&shape.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == app.session.pins[&1].content.bitmap().texture.id())));
    assert_eq!(
        app.events
            .try_iter()
            .filter(|event| matches!(event, Event::PinFrameDrawn(1)))
            .count(),
        1
    );
    for repeat in [true, false] {
        let mut shown = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.show_pins(ui.ctx());
            if repeat && ui.ctx().current_pass_index() == 0 {
                ui.ctx()
                    .request_discard("visibility must survive a discarded root pass");
            }
        });
        shown.textures_delta.clear();
        let viewport = &shown.viewport_output[&pin_id(1)];
        assert_eq!(viewport.builder.visible, Some(false));
        assert_eq!(viewport.builder.position, position);
        assert_eq!(viewport.builder.inner_size, Some(size));
        assert!(!viewport.commands.iter().any(|command| matches!(
            command,
            ViewportCommand::OuterPosition(_)
                | ViewportCommand::InnerSize(_)
                | ViewportCommand::Visible(_)
        )));
    }
}

#[test]
#[cfg(target_os = "macos")]
fn initialized_pin_can_be_shown_when_all_windows_are_occluded() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let app = tiny_pin_app(&ctx);
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pins(ui.ctx()));
    setup.textures_delta.clear();
    let mut input = egui::RawInput::default();
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .expect("root")
        .occluded = Some(true);
    input.viewports.insert(
        pin_id(1),
        egui::ViewportInfo {
            inner_rect: Some(app.session.pins[&1].window.initial),
            occluded: Some(true),
            ..Default::default()
        },
    );
    let output = ctx.run_logic(&input, |ctx| app.show_pins(ctx));
    assert!(matches!(
        output.viewport_commands[&pin_id(1)].as_slice(),
        [ViewportCommand::Visible(true)]
    ));
    assert!(
        !app.session.pins[&1]
            .window
            .first_frame_drawn
            .load(Ordering::Acquire)
    );
    let output = ctx.run_logic(&input, |ctx| app.show_pins(ctx));
    assert!(!output.viewport_commands.contains_key(&pin_id(1)));
}

#[test]
fn tiny_pin_right_click_opens_a_separate_menu_at_current_dpi() {
    for (capture_scale, current_scale) in [(1.0, 1.0), (1.0, 2.0), (2.0, 1.0)] {
        for zoom in [1.0, 1.25, 2.0] {
            let ctx = egui::Context::default();
            ctx.set_embed_viewports(false);
            ctx.set_zoom_factor(zoom);
            let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
            warmup.textures_delta.clear();
            let mut app = tiny_pin_app(&ctx);
            let pin = app.session.pins.get_mut(&1).expect("pin");
            let initial_size = pin.window.initial.size();
            pin.window.display_scale = capture_scale;
            let area =
                egui::Rect::from_min_max(egui::pos2(-2000.0, -1000.0), egui::pos2(6000.0, 4000.0));
            pin.window.work_areas = Arc::from([area]);
            let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.show_pins(ui.ctx());
                app.show_pin_menu(ui.ctx());
            });
            setup.textures_delta.clear();
            assert!(!setup.viewport_output.contains_key(&pin_menu_id()));
            let paint = setup.viewport_output[&pin_id(1)]
                .viewport_ui_cb
                .as_ref()
                .expect("pin callback");
            let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(3.0, 5.0));
            let point = bounds.center();
            let viewport_units = DESKTOP_UNITS.per_point(current_scale) * zoom;
            let area_in_view = area / viewport_units;
            let window = egui::Rect::from_min_size(
                area_in_view.right_bottom() - bounds.size(),
                bounds.size(),
            );
            let expected = area_in_view.right_bottom() - ui::pin::MENU_SIZE;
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
                let mut input = egui::RawInput {
                    viewport_id: pin_id(1),
                    screen_rect: Some(bounds),
                    events,
                    ..Default::default()
                };
                input.viewports.insert(
                    pin_id(1),
                    egui::ViewportInfo {
                        native_pixels_per_point: Some(current_scale),
                        inner_rect: Some(window),
                        ..Default::default()
                    },
                );
                let mut output = ctx.run_ui(input, |ui| paint(ui));
                output.textures_delta.clear();
            }
            let mut opened = ctx.run_ui(egui::RawInput::default(), |ui| {
                eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
                app.show_pins(ui.ctx());
                app.show_pin_menu(ui.ctx());
            });
            opened.textures_delta.clear();
            let menu = &opened.viewport_output[&pin_menu_id()].builder;
            assert_eq!(
                menu.position,
                Some(expected),
                "capture DPI={capture_scale}, current DPI={current_scale}, zoom={zoom}"
            );
            assert_eq!(menu.window_type, Some(egui::X11WindowType::PopupMenu));
            assert_eq!(menu.inner_size, Some(ui::pin::MENU_SIZE));
            assert_eq!(menu.resizable, Some(false));
            assert_eq!(menu.active, Some(!cfg!(target_os = "linux")));
            let pin = &opened.viewport_output[&pin_id(1)].builder;
            assert_eq!(pin.inner_size, Some(initial_size));
            assert!(pin.min_inner_size.is_none());
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn capture_completion_and_cancellation_do_not_request_home_activation() {
    for home_visible in [false, true] {
        for completed in [false, true] {
            let ctx = egui::Context::default();
            ctx.set_embed_viewports(false);
            let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
            warmup.textures_delta.clear();
            let mut app = app();
            app.home_visible = home_visible;
            let session = app.start_capture_request();
            app.accept_capture(session, Ok(vec![fixtures::snapshot()]), None, &ctx);
            app.test_fixtures = false;
            app.clipboard = platform::clipboard::Clipboard::ImageWriter(|_| Ok(()));
            if completed {
                app.selection_action(
                    session,
                    0,
                    overlay::Action::Select(geometry::PixelRect {
                        x: 12,
                        y: 18,
                        width: 3,
                        height: 5,
                    }),
                    &ctx,
                );
                app.sender
                    .send(Event::PinFrameDrawn(1))
                    .expect("pin painted");
            }
            let input = egui::RawInput {
                events: if completed {
                    Vec::new()
                } else {
                    vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                },
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
            });
            output.textures_delta.clear();
            assert!(matches!(app.phase, Phase::Idle));
            assert_eq!(app.session.pins.contains_key(&1), completed);
            assert!(app.layers.values().all(|layer| layer.selection.is_none()));
            assert!(
                output
                    .viewport_output
                    .values()
                    .flat_map(|viewport| &viewport.commands)
                    .all(|command| *command != ViewportCommand::Focus),
                "finishing capture must let the WM restore focus without a Home attention request"
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn fallback_popup_keeps_owner_focus_and_remains_managed() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.open_pin_menu(1, None, &ctx);
    let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pin_menu(ui.ctx()));
    setup.textures_delta.clear();
    let menu = &setup.viewport_output[&pin_menu_id()];
    assert_ne!(menu.builder.override_redirect, Some(true));
    assert_eq!(menu.builder.active, Some(false));
    let paint = menu.viewport_ui_cb.as_ref().expect("menu callback");
    for _ in 0..2 {
        let mut input = egui::RawInput {
            viewport_id: pin_menu_id(),
            focused: false,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                ui::pin::MENU_SIZE,
            )),
            ..Default::default()
        };
        input
            .viewports
            .insert(pin_menu_id(), egui::ViewportInfo::default());
        let mut output = ctx.run_ui(input, |ui| paint(ui));
        output.textures_delta.clear();
        let requests = output.viewport_output[&pin_menu_id()]
            .commands
            .iter()
            .filter(|command| **command == ViewportCommand::Focus)
            .count();
        assert_eq!(requests, 0);
    }
    assert!(app.pin_menu.is_some());
}

#[test]
fn independent_menu_closes_on_escape_focus_loss_or_native_close_without_closing_the_pin() {
    for reason in ["escape", "focus", "close"] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        app.open_pin_menu(1, None, &ctx);
        let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pin_menu(ui.ctx()));
        setup.textures_delta.clear();
        let paint = setup.viewport_output[&pin_menu_id()]
            .viewport_ui_cb
            .as_ref()
            .expect("menu callback");
        for (index, focused) in [true, reason != "focus"].into_iter().enumerate() {
            let closing = index == 1;
            let mut input = egui::RawInput {
                viewport_id: pin_menu_id(),
                focused,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    ui::pin::MENU_SIZE,
                )),
                events: if closing && reason == "escape" {
                    vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                } else {
                    vec![]
                },
                ..Default::default()
            };
            input.viewports.insert(
                pin_menu_id(),
                egui::ViewportInfo {
                    focused: Some(focused),
                    events: if closing && reason == "close" {
                        vec![egui::ViewportEvent::Close]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                },
            );
            let mut output = ctx.run_ui(input, |ui| paint(ui));
            output.textures_delta.clear();
        }
        let closed = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        assert!(app.pin_menu.is_none(), "menu must close on {reason}");
        assert!(app.session.pins.contains_key(&1));
        assert!(closed.viewport_commands[&pin_menu_id()].contains(&ViewportCommand::Close));

        app.open_pin_menu(1, None, &ctx);
        let mut input = egui::RawInput {
            viewport_id: pin_menu_id(),
            ..Default::default()
        };
        input.viewports.insert(
            pin_menu_id(),
            egui::ViewportInfo {
                events: vec![egui::ViewportEvent::Close],
                ..Default::default()
            },
        );
        let mut late = ctx.run_ui(input, |ui| paint(ui));
        late.textures_delta.clear();
        let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        assert!(
            app.pin_menu.is_some(),
            "the old callback cannot dismiss the new menu"
        );
    }
}

#[test]
fn independent_menu_actions_apply_only_to_the_menu_that_emitted_them() {
    for (close, focused, replaced) in [
        (false, false, false),
        (true, true, false),
        (false, false, true),
    ] {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = tiny_pin_app(&ctx);
        i18n::set_locale(&ctx, app.session.launcher.locale());
        let original = app.session.pins[&1].content.bitmap().pixels.clone();
        app.open_pin_menu(1, None, &ctx);
        let mut setup = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pin_menu(ui.ctx()));
        setup.textures_delta.clear();
        let paint = setup.viewport_output[&pin_menu_id()]
            .viewport_ui_cb
            .as_ref()
            .expect("menu callback");
        let mut layout_input = egui::RawInput {
            viewport_id: pin_menu_id(),
            focused,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                ui::pin::MENU_SIZE,
            )),
            ..Default::default()
        };
        layout_input
            .viewports
            .insert(pin_menu_id(), egui::ViewportInfo::default());
        let mut layout = ctx.run_ui(layout_input, |ui| paint(ui));
        layout.textures_delta.clear();
        let label =
            app.session
                .launcher
                .locale()
                .text(if close { Text::Close } else { Text::Copy });
        let point = layout
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                _ => None,
            })
            .expect("menu label");
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(point)],
            vec![button(true)],
            vec![button(false)],
        ] {
            let mut input = egui::RawInput {
                viewport_id: pin_menu_id(),
                focused,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    ui::pin::MENU_SIZE,
                )),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                pin_menu_id(),
                egui::ViewportInfo {
                    focused: Some(focused),
                    ..Default::default()
                },
            );
            let mut menu = ctx.run_ui(input, |ui| paint(ui));
            menu.textures_delta.clear();
        }
        if replaced {
            app.open_pin_menu(1, None, &ctx);
        }
        let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        if replaced {
            assert!(app.pin_menu.is_some());
            assert!(app.session.pins.contains_key(&1));
            assert!(BrowserSession::install(&ctx).image().is_none());
            assert!(
                !output
                    .viewport_commands
                    .get(&pin_menu_id())
                    .is_some_and(|commands| { commands.contains(&ViewportCommand::Close) })
            );
            continue;
        }
        assert!(app.pin_menu.is_none());
        assert_eq!(app.session.pins.contains_key(&1), !close);
        assert!(
            output.viewport_commands[&pin_menu_id()]
                .iter()
                .filter(|command| **command == ViewportCommand::Close)
                .count()
                == 1
        );
        assert!(output.platform_output.commands.is_empty());
        if close {
            assert!(BrowserSession::install(&ctx).image().is_none());
        } else {
            assert_eq!(
                BrowserSession::install(&ctx).image().as_deref(),
                Some(original.as_ref())
            );
        }
    }
}

#[test]
fn stale_menu_requests_cannot_create_a_popup_for_a_closed_pin() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    app.close_pin(1, &ctx);
    app.open_pin_menu(1, Some(egui::pos2(100.0, 100.0)), &ctx);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_pin_menu(ui.ctx()));
    output.textures_delta.clear();
    assert!(app.pin_menu.is_none());
    assert!(!output.viewport_output.contains_key(&pin_menu_id()));
}

#[test]
fn ready_and_cancel_repaint_warmed_selection_layers_without_pointer_events() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = app();
    app.layers.insert(0, Layer::idle(fixtures::display(), 0));
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.show_layers(ui.ctx()));
    output.textures_delta.clear();
    let drain = || {
        for _ in 0..4 {
            let mut input = egui::RawInput {
                viewport_id: layer_id(0),
                ..Default::default()
            };
            input.viewports.insert(
                layer_id(0),
                egui::ViewportInfo {
                    parent: Some(ViewportId::ROOT),
                    ..Default::default()
                },
            );
            let mut output = ctx.run_ui(input, |_| {});
            output.textures_delta.clear();
        }
    };
    drain();
    let repaints = Arc::new(Mutex::new(Vec::new()));
    let observed = repaints.clone();
    ctx.set_request_repaint_callback(move |info| {
        observed.lock().expect("repaint log").push(info.viewport_id);
    });
    let id = app.start_capture_request();
    app.accept_capture(id, Ok(vec![fixtures::snapshot()]), None, &ctx);
    assert!(
        repaints.lock().expect("repaint log").contains(&layer_id(0)),
        "capture completion must paint the selection without waiting for pointer input"
    );
    drain();
    repaints.lock().expect("repaint log").clear();
    app.reset_capture(&ctx);
    assert!(
        repaints.lock().expect("repaint log").contains(&layer_id(0)),
        "cancel must clear the selection without waiting for pointer input"
    );
}

#[test]
fn appearance_changes_preserve_shortcut_and_survive_restart() {
    let directory = tempfile::tempdir().expect("temporary preferences");
    let path = directory.path().join("preferences.toml");
    let ctx = egui::Context::default();
    let mut app = app();
    app.config_path = Some(path.clone());
    app.session.launcher.preferences.binding =
        Binding::parse("Ctrl+Alt+K").expect("custom binding");
    app.change_view_preferences(
        Preferences {
            theme: settings::Theme::Dark,
            icon: settings::Icon::Line,
            ..app.session.launcher.preferences
        },
        &ctx,
    );
    assert_eq!(
        app.session.launcher.preferences.binding,
        Binding::parse("Ctrl+Alt+K").expect("preserved binding")
    );
    assert_eq!(ctx.theme(), egui::Theme::Dark);
    assert_eq!(
        Preferences::load(&path).expect("restart"),
        app.session.launcher.preferences
    );
    app.apply_recorded_binding(Binding::parse("Ctrl+Shift+4").expect("new binding"), &ctx);
    let reloaded = Preferences::load(&path).expect("restart after shortcut change");
    assert_eq!(reloaded.theme, settings::Theme::Dark);
    assert_eq!(reloaded.icon, settings::Icon::Line);
    assert_eq!(
        reloaded.binding,
        Binding::parse("Ctrl+Shift+4").expect("updated binding")
    );
}

#[test]
fn native_menu_commands_keep_queue_order_and_share_copy_cleanup() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = tiny_pin_app(&ctx);
    let original = app.session.pins[&1].content.bitmap().pixels.clone();
    app.open_pin_menu(1, None, &ctx);
    assert!(app.pin_menu.is_some());
    for command in [pin::MenuCommand::Copy, pin::MenuCommand::ToggleLock] {
        app.sender
            .send(Event::Tray(tray::Action::Pin { id: 1, command }))
            .expect("native menu command");
    }
    app.sender
        .send(Event::Pin(PinAction::ClosePin(1), Default::default()))
        .expect("later close");
    let output = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(
        app.session.pins[&1].locked(),
        "the native lock must precede the queued close"
    );
    assert!(
        app.pin_menu.is_none(),
        "copy completes either menu transport"
    );
    assert_demo_image(&ctx, &output.platform_output, &original);
    assert!(output.viewport_commands[&pin_menu_id()].contains(&ViewportCommand::Close));

    app.sender
        .send(Event::Tray(tray::Action::Pin {
            id: 1,
            command: pin::MenuCommand::ToggleLock,
        }))
        .expect("unlock");
    app.sender
        .send(Event::Pin(PinAction::ClosePin(1), Default::default()))
        .expect("close after unlock");
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(app.session.pins.is_empty());
}

#[test]
fn failed_preference_save_keeps_the_current_view() {
    let directory = tempfile::tempdir().expect("temporary preferences");
    let ctx = egui::Context::default();
    i18n::set_locale(&ctx, Locale::Chinese);
    let mut app = app();
    app.config_path = Some(directory.path().to_path_buf());
    let previous = app.session.launcher.preferences;
    let previous_theme = ctx.theme();
    app.change_view_preferences(
        Preferences {
            theme: settings::Theme::Light,
            icon: settings::Icon::Metal,
            language: Language::English,
            ..previous
        },
        &ctx,
    );
    assert_eq!(app.session.launcher.preferences, previous);
    assert_eq!(ctx.theme(), previous_theme);
    assert_eq!(i18n::locale(&ctx), Locale::Chinese);
    assert!(app.session.message.is_some());
    assert_eq!(
        std::fs::read_dir(directory.path())
            .expect("directory preserved")
            .count(),
        0
    );
}
