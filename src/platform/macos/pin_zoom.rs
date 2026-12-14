use super::super::{macos, pin_window};
use snip2pin::{capture::DESKTOP_UNITS, i18n::Message, pin::Zoom};

pub(super) struct Window(objc2::rc::Retained<objc2_app_kit::NSWindow>);

impl Window {
    pub fn find(id: u64) -> Result<Option<Self>, Message> {
        Ok(Some(Self(pin_window::find(id)?)))
    }
    pub fn apply(
        &self,
        pixels: [usize; 2],
        _scale: f32,
        commands: &[Zoom],
        editing: bool,
    ) -> Result<(), Message> {
        apply_macos(&self.0, pixels, commands, editing);
        Ok(())
    }
}

fn apply_macos(
    window: &objc2_app_kit::NSWindow,
    pixels: [usize; 2],
    commands: &[Zoom],
    editing: bool,
) {
    let observed = window.contentRectForFrameRect(window.frame());
    let Some(top) = macos::desktop_top() else {
        return;
    };
    // Match the backend's top-left coordinates using the real primary screen.
    let current = macos::backend_rect(observed, top);
    if let Some(target) = snip2pin::pin::zoom_rect(
        current,
        pixels,
        DESKTOP_UNITS.window_scale(window.backingScaleFactor() as f32),
        commands,
    ) {
        let content = macos::native_rect(target, top);
        if editing {
            let current = observed.size;
            let size = content.size;
            window.setContentMinSize(objc2_foundation::NSSize::new(
                current.width.min(size.width),
                current.height.min(size.height),
            ));
            window.setContentMaxSize(objc2_foundation::NSSize::new(
                current.width.max(size.width),
                current.height.max(size.height),
            ));
        }
        window.setFrame_display(window.frameRectForContentRect(content), false);
        if editing {
            let actual = window.contentRectForFrameRect(window.frame()).size;
            window.setContentMinSize(actual);
            window.setContentMaxSize(actual);
        }
    }
}
