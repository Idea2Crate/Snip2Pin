use snip2pin::i18n::Message;
use tray_icon::menu::{ContextMenu, Menu};

#[allow(unsafe_code)]
pub(super) fn show(id: u64, build: impl FnOnce() -> Result<Menu, Message>) -> Result<(), Message> {
    use objc2::rc::Retained;

    let window = crate::platform::pin_window::find(id)?;
    let view = window
        .contentView()
        .ok_or(snip2pin::i18n::Text::PinViewMissing)?;
    let menu = build()?;
    // SAFETY: MainThreadMarker confirms AppKit's UI thread. The retained window,
    // content view and menu stay alive throughout this synchronous tracking call.
    // Only the borrowed NSView pointer is passed; no class or ownership changes.
    unsafe { menu.show_context_menu_for_nsview(Retained::as_ptr(&view).cast(), None) };
    Ok(())
}
