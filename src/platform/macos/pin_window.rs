use super::{Activation, title};
use snip2pin::i18n::{Message, Text};

pub(crate) fn find(id: u64) -> Result<objc2::rc::Retained<objc2_app_kit::NSWindow>, Message> {
    let thread = objc2::MainThreadMarker::new().ok_or(Text::UiThread)?;
    let app = objc2_app_kit::NSApplication::sharedApplication(thread);
    let title = title(id);
    app.windows()
        .iter()
        .find(|window| window.title().to_string() == title)
        .ok_or_else(|| Text::PinNotFound.into())
}

/// Called once on the UI thread to focus an existing window.
pub fn activate(_: &eframe::egui::Context, id: u64, activation: Activation) -> Result<(), Message> {
    let window = find(id)?;
    let thread = objc2::MainThreadMarker::new().ok_or(Text::UiThread)?;
    let app = objc2_app_kit::NSApplication::sharedApplication(thread);
    let key = app.keyWindow();
    window.makeKeyWindow();
    if activation == Activation::Locate
        && let Some(key) = key
        && key.windowNumber() != window.windowNumber()
        && key.level() == window.level()
    {
        // Keep the list receiving the second click when its pin overlaps Home.
        window.orderWindow_relativeTo(
            objc2_app_kit::NSWindowOrderingMode::Below,
            key.windowNumber(),
        );
    } else {
        window.orderFront(None);
    }
    Ok(())
}
