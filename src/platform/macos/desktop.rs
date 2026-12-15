use super::{Display, egui, macos, macos_access, macos_icon, pin_window};
use snip2pin::i18n::Message;

pub(super) const CJK_FONTS: &[&str] = &[
    "/System/Library/Fonts/STHeiti Light.ttc",
    "/System/Library/Fonts/PingFang.ttc",
];

pub use macos::PinLock;

pub fn set_pin_locked(id: u64, locked: bool, saved: &mut Option<PinLock>) -> Result<(), Message> {
    let window = pin_window::find(id)?;
    macos::set_locked(&window, locked, saved);
    Ok(())
}

pub fn prepare_floating_windows() -> Result<(), Message> {
    macos::prepare_floating_windows()
}

pub fn open_capture_settings() -> Result<(), Message> {
    macos_access::open_settings()
}

pub fn request_capture_permission() -> bool {
    macos_access::request()
}

pub(super) use macos_icon::update as update_icon;

/// macOS window content uses whole native points. Snap selection in source
/// pixels when a point contains an integral number of pixels. Synthetic or
/// non-integral capture densities retain the source-pixel grid instead.
pub fn selection_pixel_step(snapshot: &snip2pin::capture::Snapshot) -> [u32; 2] {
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

/// Prepare a user-requested relaunch; the caller runs it after the app has
/// dropped all native windows and global shortcuts. No waiting or polling.
pub fn relaunch_command() -> Result<std::process::Command, Message> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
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

const DISPLAY_ORIGIN_TOLERANCE: f32 = 1.0;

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

pub(super) fn work_areas(_: &[Display], bounds: Vec<egui::Rect>) -> Vec<egui::Rect> {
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
    bounds
}

pub fn pointer_position() -> Option<[f32; 2]> {
    let event = objc2_core_graphics::CGEvent::new(None)?;
    let point = objc2_core_graphics::CGEvent::location(Some(&event));
    Some([point.x as f32, point.y as f32])
}

pub fn global_shortcuts_supported() -> bool {
    true
}

pub fn finish_capture(_: &egui::Context) {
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

// Selection layers already have a higher native level than pins.
pub fn prepare_screen_layers() -> Result<(), Message> {
    Ok(())
}

#[cfg(test)]
mod tests {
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
}
