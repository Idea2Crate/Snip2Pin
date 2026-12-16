//! AppKit tracks mouse entry, inactivity, occlusion and the lifetime of the help tag.
#![allow(unsafe_code)]

use std::ffi::c_void;

use egui::{Context, Rect};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_app_kit::{NSApplication, NSScreen, NSToolTipTag, NSView, NSViewToolTipOwner, NSWindow};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

define_class!(
    // SAFETY: NSObject has no further subclass requirements. The owner and its
    // string live on the AppKit thread for the duration of the registration.
    #[unsafe(super(NSObject))]
    #[name = "Snip2PinTooltipOwner"]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<NSString>]
    struct Owner;

    unsafe impl NSObjectProtocol for Owner {}

    unsafe impl NSViewToolTipOwner for Owner {
        #[unsafe(method_id(view:stringForToolTip:point:userData:))]
        unsafe fn tooltip_text(
            &self,
            _view: &NSView,
            _tag: NSToolTipTag,
            _point: NSPoint,
            _data: *mut c_void,
        ) -> Retained<NSString> {
            self.ivars().clone()
        }
    }
);

pub(super) struct Tool {
    view: Retained<NSView>,
    tag: NSToolTipTag,
    _owner: Retained<Owner>,
}

impl Drop for Tool {
    fn drop(&mut self) {
        self.view.removeToolTip(self.tag);
    }
}

impl Tool {
    pub(super) fn attach(ctx: &Context, rect: Rect, text: &str) -> Option<Self> {
        let thread = MainThreadMarker::new()?;
        // Deferred egui viewports do not expose a raw handle. Resolve only the
        // local event position and require an AppKit window of this application.
        let (desktop, local) = ctx.input(|i| {
            let point = i.pointer.hover_pos()?;
            Some((i.viewport().inner_rect?.min + point.to_vec2(), point))
        })?;
        let scale = ctx.zoom_factor();
        let primary = NSScreen::screens(thread).firstObject()?.frame();
        let screen = NSPoint::new(
            f64::from(desktop.x * scale),
            primary.origin.y + primary.size.height - f64::from(desktop.y * scale),
        );
        let number = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(screen, 0, thread);
        let window = NSApplication::sharedApplication(thread).windowWithWindowNumber(number)?;
        let view = window.contentView()?;
        let point = view.convertPoint_fromView(window.convertPointFromScreen(screen), None);
        let mut rect = rect * scale;
        let mut local = local * scale;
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
        let owner = Owner::alloc(thread).set_ivars(NSString::from_str(text));
        // SAFETY: The initialized owner implements NSViewToolTipOwner. The tag
        // is removed before we release either object. No userData is passed.
        unsafe {
            let owner: Retained<Owner> = msg_send![super(owner), init];
            let tag = view.addToolTipRect_owner_userData(bounds, &owner, std::ptr::null_mut());
            Some(Self {
                view,
                tag,
                _owner: owner,
            })
        }
    }
}
