use snip2pin::i18n::Message;
use tray_icon::menu::{ContextMenu, Menu};

#[allow(unsafe_code)]
pub(super) fn show(id: u64, build: impl FnOnce() -> Result<Menu, Message>) -> Result<(), Message> {
    let window = crate::platform::pin_window::find(id)?;
    let menu = build()?;
    // The menu's nested message loop can fire the tooltip's pending hover timer.
    crate::platform::tooltip::dismiss_active();
    // SAFETY: This UI-thread call uses the live pin HWND found in this process.
    // Menu events only enqueue app actions; the app cannot remove the owner
    // while this synchronous native menu tracking call is still running.
    unsafe { menu.show_context_menu_for_hwnd(window as isize, None) };
    Ok(())
}
