//! AppKit tracks mouse entry, inactivity, occlusion and the lifetime of the help tag.
#![allow(unsafe_code)]

use super::Hint;
use egui::{Pos2, Rect};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSScreen, NSToolTipTag, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

pub(super) struct Tool {
    view: Retained<NSView>,
    tag: NSToolTipTag,
    _owner: Retained<NSString>,
}

impl Drop for Tool {
    fn drop(&mut self) {
        self.view.removeToolTip(self.tag);
    }
}

impl Tool {
    pub(super) fn attach(hint: &Hint, desktop: Pos2, mut local: Pos2) -> Option<Self> {
        let thread = MainThreadMarker::new()?;
        let primary = NSScreen::screens(thread).firstObject()?.frame();
        let screen = NSPoint::new(
            f64::from(desktop.x),
            primary.origin.y + primary.size.height - f64::from(desktop.y),
        );
        let number = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(screen, 0, thread);
        let window = NSApplication::sharedApplication(thread).windowWithWindowNumber(number)?;
        let view = window.contentView()?;
        let point = view.convertPoint_fromView(window.convertPointFromScreen(screen), None);
        let mut rect = hint.rect;
        if !view.isFlipped() {
            let height = view.bounds().size.height as f32;
            local.y = height - local.y;
            rect = Rect::from_min_size(egui::pos2(rect.min.x, height - rect.max.y), rect.size());
        }
        // The native origin is rounded to a physical pixel by winit.
        if (egui::pos2(point.x as f32, point.y as f32) - local).length() > 1.0 {
            return None;
        }
        window.setAllowsToolTipsWhenApplicationIsInactive(true);
        let bounds = NSRect::new(
            NSPoint::new(rect.min.x.into(), rect.min.y.into()),
            NSSize::new(rect.width().into(), rect.height().into()),
        );
        let owner = NSString::from_str(&hint.text);
        // SAFETY: AppKit accepts NSString as a tooltip owner and does not retain
        // it. Drop removes the tag before releasing the string and its view.
        let tag =
            unsafe { view.addToolTipRect_owner_userData(bounds, &owner, std::ptr::null_mut()) };
        Some(Self {
            view,
            tag,
            _owner: owner,
        })
    }
}
