//! A partially covered AppKit window can retain egui's last hover.
use egui::{Context, Pos2};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSScreen, NSWindow};
use objc2_foundation::NSPoint;

pub(crate) fn is_frontmost(ctx: &Context, anchor: Pos2) -> bool {
    let Some(title) = ctx.input(|input| input.viewport().title.clone()) else {
        // Only native winit windows have an AppKit title.
        return true;
    };
    let Some(thread) = MainThreadMarker::new() else {
        return false;
    };
    let Some(primary) = NSScreen::screens(thread).firstObject() else {
        return false;
    };
    // Test the point supplied by the window event, without monitoring the mouse.
    let point = anchor * ctx.zoom_factor();
    let frame = primary.frame();
    let point = NSPoint::new(
        f64::from(point.x),
        frame.origin.y + frame.size.height - f64::from(point.y),
    );
    let number = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(point, 0, thread);
    let exposed = NSApplication::sharedApplication(thread)
        .windowWithWindowNumber(number)
        .is_some_and(|window| window.title().to_string() == title);
    if exposed {
        // Covering just this control need not send a mouse or occlusion event.
        // Recheck only the original event point and only while showing a hint.
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    exposed
}
