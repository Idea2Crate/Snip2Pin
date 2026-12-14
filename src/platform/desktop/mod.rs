use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use eframe::egui::{self, os::OperatingSystem};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use snip2pin::capture::{DESKTOP_UNITS, Display};
use snip2pin::i18n::{Message, Text};
use snip2pin::settings::Binding;

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub mod pin_menu;

pub mod pin_window;

#[cfg(target_os = "macos")]
use snip2pin::ui::editor::{EDITOR_STYLE_WINDOW_TITLE, EDITOR_WINDOW_TITLE};

/// Convert the native viewport's observed coordinates at the desktop seam.
pub fn pin_input_space(ui: &egui::Ui) -> snip2pin::ui::pin::InputSpace {
    snip2pin::ui::pin::InputSpace {
        origin: ui.input(|input| input.viewport().inner_rect.map(|rect| rect.min)),
        scale: match DESKTOP_UNITS {
            snip2pin::pin::DesktopUnits::Points => ui.ctx().zoom_factor(),
            snip2pin::pin::DesktopUnits::Pixels => ui.ctx().pixels_per_point(),
        },
    }
}

pub mod clipboard;

#[cfg(target_os = "macos")]
#[path = "../macos/ocr.rs"]
pub mod ocr;

#[cfg(all(
    test,
    any(target_os = "macos", target_os = "windows", target_os = "linux")
))]
#[path = "../../app/tests/ocr.rs"]
pub(crate) mod ocr_tests;

pub mod pin_zoom;

pub mod quit_prompt;

#[cfg(target_os = "macos")]
#[path = "../macos/drag.rs"]
pub mod macos_drag;

#[cfg(any(target_os = "windows", target_os = "linux"))]
mod work_area;

#[cfg(target_os = "macos")]
#[path = "../macos/window.rs"]
mod macos;

#[cfg(target_os = "macos")]
pub fn activate_application() -> Result<(), Message> {
    macos::activate_application()
}

#[cfg(target_os = "macos")]
pub use macos::PinLock;

#[cfg(target_os = "macos")]
pub fn set_pin_locked(id: u64, locked: bool, saved: &mut Option<PinLock>) -> Result<(), Message> {
    let window = pin_window::find(id)?;
    macos::set_locked(&window, locked, saved);
    Ok(())
}

#[cfg(target_os = "macos")]
#[path = "../macos/icon.rs"]
pub mod macos_icon;

#[cfg(target_os = "macos")]
#[path = "../macos/access.rs"]
pub mod macos_access;

#[cfg(target_os = "macos")]
#[path = "../macos/displays.rs"]
pub mod macos_displays;

/// macOS window content uses whole native points. Snap selection in source
/// pixels when a point contains an integral number of pixels. Synthetic or
/// non-integral capture densities retain the source-pixel grid instead.
pub fn selection_pixel_step(snapshot: &snip2pin::capture::Snapshot) -> [u32; 2] {
    #[cfg(target_os = "macos")]
    {
        let pixels = snapshot.pixel_size();
        let size = snapshot.display.logical_size();
        std::array::from_fn(|axis| {
            let density = f64::from(pixels[axis]) / f64::from(size[axis]);
            let rounded = density.round();
            // Display dimensions enter as f32; allow their representation error,
            // without treating a genuinely fractional density as an integer.
            let tolerance = f64::from(f32::EPSILON) * density.abs();
            if density.is_finite()
                && rounded >= 1.0
                && rounded <= f64::from(u32::MAX)
                && (density - rounded).abs() <= tolerance
            {
                rounded as u32
            } else {
                1
            }
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = snapshot;
        [1, 1]
    }
}

pub fn capture_permission() -> bool {
    #[cfg(target_os = "macos")]
    return objc2_core_graphics::CGPreflightScreenCaptureAccess();
    #[cfg(not(target_os = "macos"))]
    true
}

pub fn request_capture_permission() -> bool {
    #[cfg(target_os = "macos")]
    return macos_access::request();
    #[cfg(not(target_os = "macos"))]
    true
}

pub fn open_capture_settings() -> Result<(), Message> {
    #[cfg(target_os = "macos")]
    return macos_access::open_settings();
    #[cfg(not(target_os = "macos"))]
    Err(Text::NoSettingsEntry.into())
}

/// Prepare a user-requested relaunch; the caller runs it after the app has
/// dropped all native windows and global shortcuts. No waiting or polling.
pub fn relaunch_command() -> Result<std::process::Command, Message> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    if let Some(bundle) = executable
        .ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))
    {
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg("-n").arg(bundle);
        return Ok(command);
    }
    Ok(std::process::Command::new(executable))
}

#[cfg(target_os = "macos")]
const DISPLAY_ORIGIN_TOLERANCE: f32 = 1.0;

#[cfg(target_os = "macos")]
fn matching_work_areas(
    bounds: Vec<egui::Rect>,
    areas: &[(egui::Rect, egui::Rect)],
) -> Vec<egui::Rect> {
    bounds
        .into_iter()
        .map(|bounds| {
            areas
                .iter()
                .find(|(frame, _)| frame.min.distance(bounds.min) < DISPLAY_ORIGIN_TOLERANCE)
                .map_or(bounds, |(_, area)| *area)
        })
        .collect()
}

/// Query usable bounds in native desktop units, in the input display order.
pub fn pin_work_areas(displays: &[Display]) -> Vec<egui::Rect> {
    let bounds: Vec<_> = displays.iter().map(Display::desktop_bounds).collect();
    if bounds.is_empty() {
        return bounds;
    }
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        work_area::read_many(displays)
            .into_iter()
            .zip(bounds)
            .map(|(area, bounds)| area.unwrap_or(bounds))
            .collect()
    }
    #[cfg(target_os = "macos")]
    if let Some(thread) = objc2::MainThreadMarker::new() {
        let screens = objc2_app_kit::NSScreen::screens(thread);
        if let Some(primary) = screens.iter().next() {
            let top = macos::primary_top(primary.frame());
            let areas: Vec<_> = screens
                .iter()
                .map(|screen| {
                    (
                        macos::backend_rect(screen.frame(), top),
                        macos::backend_rect(screen.visibleFrame(), top),
                    )
                })
                .collect();
            return matching_work_areas(bounds, &areas);
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    bounds
}

/// Read the cursor on capture entry or a user drag event, in the same coordinates
/// as xcap's monitor bounds. No event taps, global hooks, or polling are used.
pub fn pointer_position() -> Option<[f32; 2]> {
    system_pointer_position()
}

#[cfg(target_os = "macos")]
fn system_pointer_position() -> Option<[f32; 2]> {
    let event = objc2_core_graphics::CGEvent::new(None)?;
    let point = objc2_core_graphics::CGEvent::location(Some(&event));
    Some([point.x as f32, point.y as f32])
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn system_pointer_position() -> Option<[f32; 2]> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetPhysicalCursorPos};
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: A valid, writable POINT stays alive for this synchronous API call.
    (unsafe { GetPhysicalCursorPos(&mut point) } != 0).then_some([point.x as f32, point.y as f32])
}

#[cfg(target_os = "linux")]
fn system_pointer_position() -> Option<[f32; 2]> {
    use x11rb::{connection::Connection, protocol::xproto::ConnectionExt};
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let pointer = connection.query_pointer(root).ok()?.reply().ok()?;
    pointer
        .same_screen
        .then_some([f32::from(pointer.root_x), f32::from(pointer.root_y)])
}

pub fn set_app_icon(
    ctx: &egui::Context,
    variant: snip2pin::icon::Variant,
    data: Arc<egui::IconData>,
) -> Result<(), Message> {
    let viewports = ctx.input(|input| input.raw.viewports.keys().copied().collect::<Vec<_>>());
    for viewport in viewports {
        ctx.send_viewport_cmd_to(viewport, egui::ViewportCommand::Icon(Some(data.clone())));
    }
    #[cfg(target_os = "macos")]
    macos_icon::update(variant)?;
    #[cfg(not(target_os = "macos"))]
    let _ = variant;
    Ok(())
}

/// Selection windows can cover the menu bar and fullscreen applications without
/// asking macOS to create a Space. All calls stay on the verified main thread.
pub fn prepare_floating_windows() -> Result<(), Message> {
    #[cfg(target_os = "macos")]
    if let Some(main_thread) = objc2::MainThreadMarker::new() {
        use objc2_app_kit::{NSApplication, NSWindowCollectionBehavior};
        let application = NSApplication::sharedApplication(main_thread);
        for window in application.windows() {
            let title = window.title().to_string();
            let editor = matches!(
                title.as_str(),
                EDITOR_WINDOW_TITLE | EDITOR_STYLE_WINDOW_TITLE
            );
            let pin = pin_window::id_from_title(&title).is_some();
            if title == snip2pin::SELECTION_WINDOW_TITLE || pin || editor {
                let behavior = NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle
                    | NSWindowCollectionBehavior::FullScreenAuxiliary;
                if window.collectionBehavior() != behavior {
                    window.setCollectionBehavior(behavior);
                }
                if pin {
                    macos::prepare_pin(&window)?;
                }
                if editor {
                    // Keep overlapping editor tools above pins without raising
                    // either window above the Dock or menu bar or taking focus.
                    let level = objc2_core_graphics::kCGModalPanelWindowLevel as isize;
                    if window.level() != level {
                        window.setLevel(level);
                    }
                }
                if title == snip2pin::SELECTION_WINDOW_TITLE {
                    let level = (objc2_core_graphics::kCGStatusWindowLevel + 1) as isize;
                    if window.level() != level {
                        window.setLevel(level);
                    }
                    if let Some(screen) = window.screen()
                        && window.frame() != screen.frame()
                    {
                        // Raising the level does not undo an earlier work-area
                        // constraint. Restore the entire screen, including the
                        // menu bar and Dock, without a fullscreen transition.
                        window.setFrame_display(screen.frame(), false);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Raise this process's existing transparent layers without focus or geometry changes.
pub fn prepare_screen_layers() -> Result<(), Message> {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    pin_window::raise_selection()?;
    // macOS selection layers already have a higher native level than pins.
    Ok(())
}

/// Reveal prepared passive Windows layers without changing geometry or focus.
pub fn reveal_screen_layers() -> Result<(), Message> {
    #[cfg(target_os = "windows")]
    pin_window::selection_opacity(u8::MAX)?;
    Ok(())
}

/// Conceal existing passive Windows layers before changing their bounds.
pub fn conceal_screen_layers() -> Result<(), Message> {
    #[cfg(target_os = "windows")]
    pin_window::selection_opacity(0)?;
    Ok(())
}

pub fn finish_capture(ctx: &egui::Context) {
    #[cfg(target_os = "macos")]
    {
        let _ = ctx;
        if let Some(main_thread) = objc2::MainThreadMarker::new() {
            objc2_app_kit::NSCursor::arrowCursor().set();
            let application = objc2_app_kit::NSApplication::sharedApplication(main_thread);
            for window in application.windows() {
                if window.title().to_string() == snip2pin::SELECTION_WINDOW_TITLE
                    && window.isKeyWindow()
                {
                    window.resignKeyWindow();
                }
            }
            application.deactivate();
        }
    }
    #[cfg(target_os = "windows")]
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
    // Hiding the Linux selection layer lets the WM restore the previous focus.
    // Activating Home here can instead produce a GNOME "window is ready" notice
    // when focus-stealing prevention rejects that unsolicited activation.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = ctx;
}

/// A GUI-subsystem executable has no visible stderr when opened from Explorer.
#[cfg(target_os = "windows")]
pub fn show_startup_error(error: &str) {
    use snip2pin::{i18n::Text, settings::Preferences};
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    let language = snip2pin::settings::path()
        .and_then(|path| Preferences::load(&path).ok())
        .unwrap_or_default()
        .language;
    let locale = language.resolve(snip2pin::i18n::Locale::system());
    let title: Vec<u16> = locale
        .text(Text::StartupFailed)
        .encode_utf16()
        .chain([0])
        .collect();
    let body: Vec<u16> = error.encode_utf16().chain([0]).collect();
    // SAFETY: This ownerless native dialog can run even when graphics setup
    // failed. Both null-terminated buffers remain owned until it returns.
    #[allow(unsafe_code)]
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn prepare_home_window(ctx: &egui::Context) {
    use egui::{ViewportCommand, ViewportId};
    // The shared GL config needs alpha for capture layers. Restore AppKit's
    // window background only on Home once it leaves transparent bootstrap.
    #[cfg(target_os = "macos")]
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Transparent(false));
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Decorations(true));
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::MousePassthrough(false));
}

pub fn window_options(options: eframe::NativeOptions) -> eframe::NativeOptions {
    #[cfg(target_os = "macos")]
    if std::env::args().any(|arg| arg == "--background") {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        let mut options = options;
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_activate_ignoring_other_apps(false);
        }));
        return options;
    }
    // XWayland preserves window-level requests that native Wayland cannot make.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() {
        use winit::platform::x11::EventLoopBuilderExtX11;
        let mut options = options;
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_x11();
        }));
        return options;
    }
    options
}

pub struct Shortcut {
    manager: GlobalHotKeyManager,
    key: Option<HotKey>,
    recovery: Option<HotKey>,
    active_id: Arc<AtomicU64>,
}

pub fn global_shortcuts_supported() -> bool {
    !(cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some())
}

impl Shortcut {
    pub fn capture_registered(&self) -> bool {
        self.key.is_some()
    }
    pub fn register(
        binding: Binding,
        os: OperatingSystem,
        on_shortcut: impl Fn(u32) + Send + Sync + 'static,
    ) -> Result<(Self, Option<Message>), Message> {
        if !global_shortcuts_supported() {
            return Err(Text::WaylandShortcut.into());
        }
        let manager = GlobalHotKeyManager::new().map_err(|error| error.to_string())?;
        // Independent registration: a conflict must never disable the other
        // shortcut, especially the recovery path for inaccessible locked pins.
        let (key, recovery, warning) = register_shortcuts(binding, os, |key| {
            manager.register(key).map_err(|error| error.to_string())
        });
        let active_id = Arc::new(AtomicU64::new(
            key.map_or(u64::MAX, |key| u64::from(key.id())),
        ));
        let handler_id = active_id.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed
                && (recovery.is_some_and(|key| event.id == key.id())
                    || u64::from(event.id) == handler_id.load(Ordering::Acquire))
            {
                on_shortcut(event.id);
            }
        }));
        Ok((
            Self {
                manager,
                key,
                recovery,
                active_id,
            },
            warning,
        ))
    }

    pub fn replace(&mut self, binding: Binding, os: OperatingSystem) -> Result<(), Message> {
        binding.validate_capture(os)?;
        let key = binding.0;
        if Some(key) == self.key {
            return Ok(());
        }
        // Register first so a conflict leaves the existing shortcut working.
        self.manager
            .register(key)
            .map_err(|error| Text::ShortcutError.with(error))?;
        if let Some(previous) = self.key
            && let Err(error) = self.manager.unregister(previous)
        {
            let _ = self.manager.unregister(key);
            return Err(Text::UpdateShortcutError.with(error));
        }
        self.key = Some(key);
        self.active_id.store(u64::from(key.id()), Ordering::Release);
        Ok(())
    }
}

impl Drop for Shortcut {
    fn drop(&mut self) {
        for key in [self.key, self.recovery].into_iter().flatten() {
            let _ = self.manager.unregister(key);
        }
        GlobalHotKeyEvent::set_event_handler(None::<fn(GlobalHotKeyEvent)>);
    }
}

fn register_shortcuts(
    binding: Binding,
    os: OperatingSystem,
    mut register: impl FnMut(HotKey) -> Result<(), String>,
) -> (Option<HotKey>, Option<HotKey>, Option<Message>) {
    let mut warnings = Vec::new();
    let capture = binding
        .validate_capture(os)
        .and_then(|()| register(binding.0).map_err(|error| Text::ShortcutError.with(error)));
    let key = match capture {
        Ok(()) => Some(binding.0),
        Err(error) => {
            warnings.push(error);
            None
        }
    };
    let recovery = Binding::unlock_all(os).0;
    let recovery = match register(recovery) {
        Ok(()) => Some(recovery),
        Err(error) => {
            warnings.push(Text::UnlockShortcutError.with(error));
            None
        }
    };
    let warning = (!warnings.is_empty()).then_some(Message::Combined(warnings));
    (key, recovery, warning)
}

#[cfg(test)]
mod shortcut_tests {

    #[test]
    fn registration_conflicts_never_disable_the_other_shortcut() {
        use super::*;
        let os = OperatingSystem::default();
        for (capture_fails, recovery_fails) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut attempted = Vec::new();
            let (capture, recovery, warning) = register_shortcuts(Binding::default(), os, |key| {
                attempted.push(key);
                if (key == Binding::default().0 && capture_fails)
                    || (key == Binding::unlock_all(os).0 && recovery_fails)
                {
                    Err("generated conflict".into())
                } else {
                    Ok(())
                }
            });
            assert_eq!(attempted, [Binding::default().0, Binding::unlock_all(os).0]);
            assert_eq!(capture.is_none(), capture_fails);
            assert_eq!(recovery.is_none(), recovery_fails);
            assert_eq!(warning.is_some(), capture_fails || recovery_fails);
            if capture_fails && recovery_fails {
                let Message::Combined(errors) = warning.expect("both failures") else {
                    panic!("typed failures")
                };
                assert_eq!(errors.len(), 2);
            }
        }
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "C:\\Windows\\Fonts\\msyh.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "system-cjk".into(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                family.insert(0, "system-cjk".into());
            }
            ctx.set_fonts(fonts);
            break;
        }
    }
}

#[cfg(test)]
mod selection_grid_tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn work_areas_match_origins_in_input_order_and_preserve_unavailable_fallbacks() {
        use eframe::egui::{Rect, pos2, vec2};
        let left = Rect::from_min_size(pos2(-1280.0, 56.0), vec2(1280.0, 1024.0));
        let above = Rect::from_min_size(pos2(0.0, -900.0), vec2(1600.0, 900.0));
        let unmatched = Rect::from_min_size(pos2(3000.0, 0.0), vec2(100.0, 100.0));
        let usable_left = Rect::from_min_max(left.min + vec2(0.0, 24.0), left.max);
        let usable_above = Rect::from_min_max(above.min, above.max - vec2(0.0, 40.0));
        let areas = [(left, usable_left), (above, usable_above)];
        assert_eq!(
            super::matching_work_areas(
                vec![above.translate(vec2(0.5, 0.0)), unmatched, left],
                &areas
            ),
            vec![usable_above, unmatched, usable_left]
        );
        assert_eq!(super::matching_work_areas(vec![left], &[]), vec![left]);
        let outside_tolerance = left.translate(vec2(1.0, 0.0));
        assert_eq!(
            super::matching_work_areas(vec![outside_tolerance], &areas),
            vec![outside_tolerance]
        );
    }

    #[test]
    fn source_density_selects_native_steps_without_native_services() {
        use eframe::egui::{Color32, ColorImage};
        use snip2pin::capture::{Display, Snapshot};
        use std::sync::Arc;

        let mut snapshot = Snapshot {
            display: Display {
                id: 0,
                origin: [0.0, 0.0],
                size: [960.0, 600.0],
                scale: 1.0,
            },
            pixels: Arc::new(ColorImage::filled([960, 600], Color32::BLACK)),
            windows: Arc::from([]),
        };
        for (size, mac_step) in [
            ([480.0, 300.0], [2, 2]),
            ([480.0, 200.0], [2, 3]),
            ([680.0, 420.0], [1, 1]),
            ([0.0, f32::NAN], [1, 1]),
        ] {
            snapshot.display.size = size;
            let expected = if cfg!(target_os = "macos") {
                mac_step
            } else {
                [1, 1]
            };
            assert_eq!(super::selection_pixel_step(&snapshot), expected);
        }
    }
}
