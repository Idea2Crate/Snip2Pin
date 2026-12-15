//! AppKit presentation without replacing backend classes or delegates.
use objc2_app_kit::{NSApplication, NSScreen, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use snip2pin::i18n::{Message, Text};

/// The primary screen's top defines the backend's native-point desktop origin.
pub fn desktop_top() -> Option<f64> {
    let thread = objc2::MainThreadMarker::new()?;
    let primary = NSScreen::screens(thread).firstObject()?;
    Some(primary_top(primary.frame()))
}

pub fn primary_top(frame: NSRect) -> f64 {
    frame.origin.y + frame.size.height
}

pub fn backend_rect(rect: NSRect, top: f64) -> eframe::egui::Rect {
    eframe::egui::Rect::from_min_size(
        eframe::egui::pos2(
            rect.origin.x as f32,
            (top - rect.origin.y - rect.size.height) as f32,
        ),
        eframe::egui::vec2(rect.size.width as f32, rect.size.height as f32),
    )
}

pub fn native_rect(rect: eframe::egui::Rect, top: f64) -> NSRect {
    NSRect::new(
        NSPoint::new(f64::from(rect.min.x), top - f64::from(rect.max.y)),
        NSSize::new(f64::from(rect.width()), f64::from(rect.height())),
    )
}

/// Original native constraints, restored exactly when a pin is unlocked.
pub struct PinLock {
    min: NSSize,
    max: NSSize,
    movable: bool,
}

pub fn set_locked(window: &NSWindow, locked: bool, saved: &mut Option<PinLock>) {
    if locked && saved.is_none() {
        *saved = Some(PinLock {
            min: window.contentMinSize(),
            max: window.contentMaxSize(),
            movable: window.isMovable(),
        });
        let size = window.contentRectForFrameRect(window.frame()).size;
        // Keep the backend's resizable style unchanged. Changing style masks on
        // an ordered, spanning window needlessly reconfigures its presentation.
        window.setContentMinSize(size);
        window.setContentMaxSize(size);
        window.setMovable(false);
    } else if !locked && let Some(original) = saved.take() {
        window.setContentMaxSize(original.max);
        window.setContentMinSize(original.min);
        window.setMovable(original.movable);
    }
}

/// Explicit Home requests must activate the application even if its window
/// is already key: key-window status alone does not imply foreground activation.
pub fn activate_application() -> Result<(), Message> {
    let thread = objc2::MainThreadMarker::new().ok_or(Text::UiThread)?;
    let app = NSApplication::sharedApplication(thread);
    app.unhideWithoutActivation();
    // Supports the minimum macOS 13 target, matching winit's activation API.
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    Ok(())
}

/// Keep hints above both the image and its editing tools, below the Dock and
/// the capture overlay. Never activate a window when adjusting its level.
pub fn prepare_floating_windows() -> Result<(), Message> {
    use objc2_app_kit::NSWindowCollectionBehavior;
    use objc2_core_graphics::{
        kCGFloatingWindowLevel, kCGModalPanelWindowLevel, kCGStatusWindowLevel,
        kCGUtilityWindowLevel,
    };
    use snip2pin::ui::{editor, tooltip};

    let thread = objc2::MainThreadMarker::new().ok_or(Text::UiThread)?;
    let application = NSApplication::sharedApplication(thread);
    let behavior = NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::Stationary
        | NSWindowCollectionBehavior::IgnoresCycle
        | NSWindowCollectionBehavior::FullScreenAuxiliary;
    for window in application.windows() {
        let title = window.title().to_string();
        let level = match title.as_str() {
            snip2pin::SELECTION_WINDOW_TITLE => kCGStatusWindowLevel + 1,
            tooltip::WINDOW_TITLE => kCGUtilityWindowLevel,
            editor::EDITOR_WINDOW_TITLE | editor::EDITOR_STYLE_WINDOW_TITLE => {
                kCGModalPanelWindowLevel
            }
            name if super::pin_window::id_from_title(name).is_some() => kCGFloatingWindowLevel,
            _ => continue,
        };
        if window.collectionBehavior() != behavior {
            window.setCollectionBehavior(behavior);
        }
        if window.level() != level as isize {
            window.setLevel(level as isize);
        }
        // Raising the level does not undo an earlier work-area constraint.
        // Restore the whole screen without asking macOS to create a Space.
        if title == snip2pin::SELECTION_WINDOW_TITLE
            && let Some(screen) = window.screen()
            && window.frame() != screen.frame()
        {
            window.setFrame_display(screen.frame(), false);
        }
    }
    Ok(())
}

#[cfg(test)]
mod coordinate_tests {
    #[test]
    fn backend_coordinates_round_trip_negative_and_above_primary_screens() {
        use super::*;
        let top = primary_top(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(1920.0, 1080.0),
        ));
        for (native, expected) in [
            (
                NSRect::new(NSPoint::new(-1280.0, 0.0), NSSize::new(1280.0, 1024.0)),
                eframe::egui::Rect::from_min_size(
                    eframe::egui::pos2(-1280.0, 56.0),
                    eframe::egui::vec2(1280.0, 1024.0),
                ),
            ),
            (
                NSRect::new(NSPoint::new(0.0, 1080.0), NSSize::new(1600.0, 900.0)),
                eframe::egui::Rect::from_min_size(
                    eframe::egui::pos2(0.0, -900.0),
                    eframe::egui::vec2(1600.0, 900.0),
                ),
            ),
        ] {
            assert_eq!(backend_rect(native, top), expected);
            assert_eq!(native_rect(expected, top), native);
        }
    }
}
