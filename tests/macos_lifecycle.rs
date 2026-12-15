#[cfg(target_os = "macos")]
#[path = "../src/platform/desktop/mod.rs"]
#[allow(dead_code)]
mod platform;

#[cfg(target_os = "macos")]
fn main() {
    use eframe::egui;
    use snip2pin::{capture, geometry, pin};
    use std::sync::Arc;
    use winit::{
        application::ApplicationHandler,
        dpi::{LogicalPosition, LogicalSize},
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS},
        window::{Theme, Window, WindowId, WindowLevel},
    };

    struct TransparentOrder {
        window: objc2::rc::Retained<objc2_app_kit::NSWindow>,
        frame: objc2_foundation::NSRect,
        style: objc2_app_kit::NSWindowStyleMask,
    }
    impl TransparentOrder {
        fn assert_unchanged(&self, app: &objc2_app_kit::NSApplication) {
            assert_eq!(
                self.window.frame(),
                self.frame,
                "viewport info moved the pin"
            );
            assert_eq!(self.window.styleMask(), self.style);
            assert_eq!(
                self.window.contentRectForFrameRect(self.window.frame()),
                self.frame,
                "content origin and size must remain unchanged"
            );
            let view = self.window.contentView().expect("ordered pin content view");
            assert_eq!(
                self.window
                    .convertRectToScreen(view.convertRect_toView(view.bounds(), None)),
                self.frame,
                "content view must fill the pin"
            );
            assert_eq!(self.window.alphaValue(), 0.0);
            assert!(self.window.ignoresMouseEvents());
            assert!(!self.window.isKeyWindow() && !app.isActive());
        }
    }
    impl Drop for TransparentOrder {
        fn drop(&mut self) {
            self.window.close();
        }
    }

    #[derive(Default)]
    struct Lifecycle {
        transparent_orders: Vec<TransparentOrder>,
        top_windows: Vec<Window>,
    }
    impl ApplicationHandler for Lifecycle {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            let drag = platform::macos_drag::DragEvents::install().expect("local drag monitor");
            drop(drag);
            let sizes = [(300.0, 200.0), (1.0, 1.0), (12.0, 120.0)];
            let images: Vec<_> = sizes
                .iter()
                .enumerate()
                .map(|(index, &(width, height))| {
                    event_loop
                        .create_window(
                            Window::default_attributes()
                                .with_title(format!("Snip2Pin · 贴图 {index}"))
                                .with_decorations(false)
                                .with_resizable(true)
                                .with_transparent(false)
                                .with_window_level(WindowLevel::AlwaysOnTop)
                                .with_inner_size(LogicalSize::new(width, height))
                                .with_visible(false),
                        )
                        .expect("hidden resizable image window")
                })
                .collect();
            platform::prepare_floating_windows().expect("prepare native windows");
            let thread = objc2::MainThreadMarker::new().expect("main thread");
            let app = objc2_app_kit::NSApplication::sharedApplication(thread);
            for background in [false, true] {
                let ctx = egui::Context::default();
                let title = format!("Snip2Pin Home {background}");
                let home = event_loop
                    .create_window(
                        Window::default_attributes()
                            .with_title(&title)
                            .with_transparent(true)
                            .with_decorations(!background)
                            .with_visible(false),
                    )
                    .expect("hidden home window");
                let native = app
                    .windows()
                    .iter()
                    .find(|window| window.title().to_string() == title)
                    .expect("home");
                let output =
                    ctx.run_logic(&egui::RawInput::default(), platform::home_window::prepare);
                egui_winit::process_viewport_commands(
                    &ctx,
                    &mut Default::default(),
                    output.viewport_commands[&egui::ViewportId::ROOT].clone(),
                    &home,
                    &mut Vec::new(),
                );
                assert!(
                    native.isOpaque(),
                    "transparent Home, background={background}"
                );
                assert!(!native.titlebarAppearsTransparent());
                assert!(!native.isVisible());
            }
            let windows = app.windows();
            assert_eq!(
                windows
                    .iter()
                    .filter(|window| window.title().to_string().starts_with("Snip2Pin ·"))
                    .count(),
                images.len(),
                "each pin has one native image window and no auxiliary controls window"
            );
            for (index, (image, (initial_width, initial_height))) in
                images.iter().zip(sizes).enumerate()
            {
                let title = format!("Snip2Pin · 贴图 {index}");
                let native = windows
                    .iter()
                    .find(|window| window.title().to_string() == title)
                    .expect("image");
                let class = native.class();
                assert!(
                    native
                        .styleMask()
                        .contains(objc2_app_kit::NSWindowStyleMask::Resizable)
                );
                assert!(image.is_resizable());
                assert!(native.parentWindow().is_none());
                let initial = native.contentRectForFrameRect(native.frame());
                if index == 0 {
                    let original = native.frame();
                    let mut frames = vec![original];
                    let screens = objc2_app_kit::NSScreen::screens(thread);
                    if let Some(first) = screens.iter().next() {
                        let a = first.frame();
                        for other in screens.iter().skip(1) {
                            let b = other.frame();
                            let low = a.origin.y.max(b.origin.y);
                            let high = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
                            if high <= low {
                                continue;
                            }
                            let x = a.origin.x.max(b.origin.x);
                            let frame = objc2_foundation::NSRect::new(
                                objc2_foundation::NSPoint::new(
                                    x - initial_width / 2.0,
                                    (low + high - initial_height) / 2.0,
                                ),
                                initial.size,
                            );
                            frames.push(frame);
                        }
                    }
                    for frame in frames {
                        native.setFrame_display(frame, false);
                        let before = native.frame();
                        let view = native.contentView().expect("spanning content");
                        let view_before = view.frame();
                        let style = native.styleMask();
                        let min = native.contentMinSize();
                        let max = native.contentMaxSize();
                        let movable = native.isMovable();
                        let mut limits = None;
                        for locked in [true, true, false, false] {
                            platform::set_pin_locked(index as u64, locked, &mut limits)
                                .expect("native lock constraints");
                            platform::prepare_floating_windows().expect("prepare spanning lock");
                            assert_eq!(
                                native.styleMask(),
                                style,
                                "lock must not reconfigure the window style"
                            );
                            assert_eq!(
                                native.contentMinSize(),
                                if locked { before.size } else { min }
                            );
                            assert_eq!(
                                native.contentMaxSize(),
                                if locked { before.size } else { max }
                            );
                            assert_eq!(native.isMovable(), !locked && movable);
                            assert_eq!(
                                native.frame(),
                                before,
                                "lock changed the spanning native frame"
                            );
                            assert_eq!(
                                view.frame(),
                                view_before,
                                "lock clipped the native content view"
                            );
                            assert!(
                                !native.isVisible() && !native.isKeyWindow() && !app.isActive()
                            );
                        }
                    }
                    native.setFrame_display(original, false);
                    if index == 0 {
                        let initial_style = native.styleMask();
                        let before = native.contentRectForFrameRect(native.frame());
                        let anchor = [0.23, 0.71];
                        let point = (
                            before.origin.x + before.size.width * f64::from(anchor[0]),
                            before.origin.y + before.size.height * (1.0 - f64::from(anchor[1])),
                        );
                        let primary = objc2_app_kit::NSScreen::screens(thread)
                            .firstObject()
                            .expect("primary screen");
                        let top = primary.frame().origin.y + primary.frame().size.height;
                        let mut zoom = platform::pin_zoom::PinZoom::new(index as u64);
                        for factor in [1.25, 0.8, 1.01] {
                            let outcome = zoom
                                .apply(
                                    [600, 400],
                                    native.backingScaleFactor() as f32,
                                    &[pin::Zoom::At {
                                        factor,
                                        anchor: pin::ZoomAnchor {
                                            fraction: anchor,
                                            screen: Some([point.0 as f32, (top - point.1) as f32]),
                                        },
                                    }],
                                    false,
                                )
                                .expect("atomic anchored zoom");
                            assert_eq!(outcome, platform::pin_zoom::Outcome::Applied);
                            let actual = native.contentRectForFrameRect(native.frame());
                            let moved = (
                                actual.origin.x + actual.size.width * f64::from(anchor[0]),
                                actual.origin.y + actual.size.height * (1.0 - f64::from(anchor[1])),
                            );
                            assert!(
                                (moved.0 - point.0).abs() < 1.0 && (moved.1 - point.1).abs() < 1.0,
                                "native content anchor drifted: factor={factor}, before={before:?}, actual={actual:?}, point={point:?}, moved={moved:?}"
                            );
                            assert_eq!(native.styleMask(), initial_style);
                            assert!(
                                !native.isVisible() && !native.isKeyWindow() && !app.isActive()
                            );
                        }
                        native.setFrame_display(original, false);
                    }
                }
                #[cfg(test)]
                if index == 0 {
                    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
                    use objc2_foundation::NSPoint;
                    let view = native.contentView().expect("pin view");
                    let point = NSPoint::new(111.7, 74.1);
                    let window_point = view.convertPoint_toView(point, None);
                    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                        NSEventType::LeftMouseDown, window_point, NSEventModifierFlags::empty(),
                        123.0, native.windowNumber(), None, 42, 1, 1.0,
                    ).expect("synthetic press; never posted to AppKit");
                    let drag = platform::macos_drag::DragEvents::default();
                    drag.record_native_for_test(event);
                    let physical = [
                        point.x * native.backingScaleFactor(),
                        point.y * native.backingScaleFactor(),
                    ];
                    for zoom in [1.0, 1.25, 2.0] {
                        let pixels_per_point = image.scale_factor() as f32 * zoom;
                        let origin = egui::pos2(
                            physical[0] as f32 / pixels_per_point,
                            physical[1] as f32 / pixels_per_point,
                        );
                        let requests = drag.requests();
                        assert!(
                            requests
                                .matching(index as u64, origin, pixels_per_point)
                                .is_some()
                        );
                        assert!(
                            requests
                                .matching(index as u64 + 1, origin, pixels_per_point)
                                .is_none()
                        );
                        assert!(
                            requests
                                .matching(
                                    index as u64,
                                    origin + egui::vec2(1.0, 0.0),
                                    pixels_per_point
                                )
                                .is_none()
                        );
                    }
                    println!(
                        "macOS synthetic original-press mapping passed without event delivery"
                    );
                }
                assert_eq!(initial.size.width, initial_width);
                assert_eq!(initial.size.height, initial_height);
                assert!(native.contentMinSize().width <= 1.0);
                assert!(native.contentMinSize().height <= 1.0);
                assert_eq!(
                    native.level(),
                    objc2_core_graphics::kCGFloatingWindowLevel as isize
                );
                for (width, height) in [
                    (350.0, 230.0),
                    (1.0, 1.0),
                    (12.0, 120.0),
                    (26.0, 56.0),
                    (56.0, 26.0),
                ] {
                    let _ = image.request_inner_size(LogicalSize::new(width, height));
                    let actual = native.contentRectForFrameRect(native.frame());
                    assert_eq!(actual.size.width, width);
                    assert_eq!(actual.size.height, height);
                    assert_eq!(
                        actual,
                        native.frame(),
                        "borderless image content fills the native window"
                    );
                    image.set_outer_position(LogicalPosition::new(100.0, 180.0));
                    for theme in [Some(Theme::Dark), Some(Theme::Light), None] {
                        image.set_theme(theme);
                    }
                    platform::prepare_floating_windows().expect("repeat style preparation");
                    assert_eq!(
                        native.class(),
                        class,
                        "do not replace observed native classes"
                    );
                    assert!(native.parentWindow().is_none());
                    assert!(native.contentMinSize().width <= 1.0);
                    assert!(native.contentMinSize().height <= 1.0);
                    assert_eq!(
                        native.contentRectForFrameRect(native.frame()),
                        native.frame()
                    );
                    assert!(!native.isVisible());
                    assert!(!native.isKeyWindow());
                    assert!(!app.isActive());
                }
            }
            drop(windows);

            // Exercise the production selection/placement chain and the same
            // egui-winit builder application used by eframe's native backend.
            // Generated source pixels never enter clipboard or capture APIs.
            let snapshot = capture::Snapshot {
                windows: Arc::from([]),
                display: capture::Display {
                    id: 42,
                    origin: [0.0, 0.0],
                    size: [1000.0, 800.0],
                    scale: 2.0,
                },
                pixels: Arc::new(egui::ColorImage::filled([2000, 1600], egui::Color32::BLACK)),
            };
            let selected = geometry::selection_with_step(
                [100.5, 150.5],
                [400.5, 350.5],
                [1000.0, 800.0],
                snapshot.pixel_size(),
                platform::selection_pixel_step(&snapshot),
            )
            .expect("canonical Retina selection");
            assert_eq!(
                selected,
                geometry::PixelRect {
                    x: 200,
                    y: 300,
                    width: 602,
                    height: 402
                }
            );
            let placement = geometry::pin_placement(
                selected,
                snapshot.pixel_size(),
                snapshot.display.position(),
                snapshot.display.logical_size(),
            );
            let screens = objc2_app_kit::NSScreen::screens(thread);
            let primary = screens.iter().next().expect("native display").frame();
            let desktop_top = primary.origin.y + primary.size.height;
            let mut aligned_windows = Vec::new();
            for (index, zoom) in [1.0, 1.25, 2.0].into_iter().enumerate() {
                let ctx = egui::Context::default();
                ctx.set_zoom_factor(zoom);
                let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
                warmup.textures_delta.clear();
                let area = egui::Rect::from_min_size(
                    snapshot.display.position().into(),
                    snapshot.display.logical_size().into(),
                );
                let initial = pin::initial_image_rect(
                    placement,
                    area,
                    capture::DESKTOP_UNITS.coordinate_ratio(
                        snapshot.display.scale,
                        zoom,
                        snapshot.display.scale * zoom,
                    ),
                );
                let title = platform::pin_window::title((images.len() + index) as u64);
                let builder = egui::ViewportBuilder::default()
                    .with_title(&title)
                    .with_decorations(false)
                    .with_transparent(false)
                    .with_has_shadow(true)
                    .with_position(initial.min)
                    .with_inner_size(initial.size())
                    .with_resizable(true)
                    .with_always_on_top()
                    .with_active(false)
                    .with_taskbar(false)
                    .with_visible(false);
                let image = event_loop
                    .create_window(egui_winit::create_winit_window_attributes(
                        &ctx,
                        builder.clone(),
                    ))
                    .expect("hidden canonical image window");
                egui_winit::apply_viewport_builder_to_window(&ctx, &image, &builder);
                platform::prepare_floating_windows().expect("prepare canonical image window");
                let position = image
                    .inner_position()
                    .expect("native content position")
                    .to_logical::<f64>(image.scale_factor());
                let size = image.inner_size().to_logical::<f64>(image.scale_factor());
                assert_eq!([position.x, position.y], [100.0, 150.0], "zoom={zoom}");
                assert_eq!([size.width, size.height], [301.0, 201.0], "zoom={zoom}");

                // Inspect raw AppKit doubles too: winit's physical integer
                // getters must not conceal a fractional native frame.
                let native = app
                    .windows()
                    .into_iter()
                    .find(|window| window.title().to_string() == title)
                    .expect("canonical native image");
                assert_eq!(
                    native.collectionBehavior(),
                    objc2_app_kit::NSWindowCollectionBehavior::CanJoinAllSpaces
                        | objc2_app_kit::NSWindowCollectionBehavior::Stationary
                        | objc2_app_kit::NSWindowCollectionBehavior::IgnoresCycle
                        | objc2_app_kit::NSWindowCollectionBehavior::FullScreenAuxiliary,
                    "canonical image must pass through native preparation"
                );
                let content = native.contentRectForFrameRect(native.frame());
                let view = native.contentView().expect("content view");
                let view_screen =
                    native.convertRectToScreen(view.convertRect_toView(view.bounds(), None));
                assert_eq!(content, native.frame());
                assert_eq!(content, view_screen);
                assert_eq!(
                    [
                        content.origin.x,
                        desktop_top - content.origin.y - content.size.height
                    ],
                    [100.0, 150.0],
                    "raw origin, zoom={zoom}"
                );
                assert_eq!(
                    [content.size.width, content.size.height],
                    [301.0, 201.0],
                    "raw size, zoom={zoom}"
                );
                assert!(!native.isVisible());
                assert!(!native.isKeyWindow());
                assert!(!app.isActive());
                aligned_windows.push(image);
            }
            drop(aligned_windows);
            // Initialize while hidden, as the app does before its first paint.
            // Then order only transparent, input-ignoring test windows.
            for (index, screen) in screens.iter().enumerate() {
                let size = [188.0, 148.0];
                let visible = screen.visibleFrame();
                let position = [
                    (visible.origin.x + (visible.size.width - f64::from(size[0])) / 2.0).floor()
                        as f32,
                    (desktop_top - visible.origin.y - visible.size.height) as f32,
                ];
                let ctx = egui::Context::default();
                let title = format!("Snip2Pin · 贴图 ordered-{index}");
                let builder = egui::ViewportBuilder::default()
                    .with_title(&title)
                    .with_decorations(false)
                    .with_transparent(false)
                    .with_has_shadow(true)
                    .with_position(position)
                    .with_inner_size(size)
                    .with_resizable(true)
                    .with_always_on_top()
                    .with_active(false)
                    .with_taskbar(false)
                    .with_visible(false);
                let image = event_loop
                    .create_window(egui_winit::create_winit_window_attributes(
                        &ctx,
                        builder.clone(),
                    ))
                    .expect("initially hidden ordered test pin");
                egui_winit::apply_viewport_builder_to_window(&ctx, &image, &builder);
                let native = app
                    .windows()
                    .into_iter()
                    .find(|window| window.title().to_string() == title)
                    .expect("native ordered test pin");
                native.setAlphaValue(0.0);
                native.setIgnoresMouseEvents(true);
                let guard = TransparentOrder {
                    frame: native.frame(),
                    style: native.styleMask(),
                    window: native,
                };
                guard.assert_unchanged(&app);
                assert!(!guard.window.isVisible());
                assert_eq!(
                    guard.frame.origin.y + guard.frame.size.height,
                    visible.origin.y + visible.size.height,
                    "test pin starts directly below the menu bar"
                );
                assert_eq!(
                    [guard.frame.size.width, guard.frame.size.height],
                    size.map(f64::from)
                );
                let mut viewport_info = egui::ViewportInfo::default();
                egui_winit::update_viewport_info(&mut viewport_info, &ctx, &image, true);
                guard.assert_unchanged(&app);
                image.set_visible(true);
                guard.assert_unchanged(&app);
                egui_winit::update_viewport_info(&mut viewport_info, &ctx, &image, false);
                guard.assert_unchanged(&app);
                self.transparent_orders.push(guard);
                self.top_windows.push(image);
            }
            drop(images);
        }
        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            let thread = objc2::MainThreadMarker::new().expect("main thread");
            let app = objc2_app_kit::NSApplication::sharedApplication(thread);
            for guard in &self.transparent_orders {
                guard.assert_unchanged(&app);
            }
            self.transparent_orders.clear();
            self.top_windows.clear();
            event_loop.exit();
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }
    let event_loop = EventLoop::builder()
        .with_activation_policy(ActivationPolicy::Prohibited)
        .with_activate_ignoring_other_apps(false)
        .build()
        .expect("hidden event loop");
    event_loop
        .run_app(&mut Lifecycle::default())
        .expect("native lifecycle");
    println!(
        "macOS invisible native image lifecycle passed; visible live-resize remains unverified"
    );
}

#[cfg(not(target_os = "macos"))]
fn main() {}
