//! Native context menus use the current pointer and the owning pin window.
use eframe::egui::os::OperatingSystem;
use snip2pin::{
    i18n::{Locale, Message, Text},
    pin::{MenuCommand, TextRecognition},
};
use tray_icon::menu::{
    ContextMenu, Menu, MenuItem, PredefinedMenuItem, Submenu, accelerator::Accelerator,
};

fn menu(
    id: u64,
    locale: Locale,
    locked: bool,
    editing: bool,
    recognition: &TextRecognition,
) -> Result<Menu, Message> {
    let menu = Menu::new();
    let item = |command: MenuCommand| {
        let accelerator = command
            .shortcut(OperatingSystem::from_target_os())
            .map(|(modifiers, key)| Accelerator::new(modifiers, key));
        MenuItem::with_id(
            format!("{}:{id}", command.key()),
            locale.text(command.text(locked, recognition)),
            command.enabled_in_menu(locked, editing, recognition),
            accelerator,
        )
    };
    for command in MenuCommand::PRIMARY {
        menu.append(&item(command))
            .map_err(|error| error.to_string())?;
    }
    let more = Submenu::new(locale.text(Text::MoreActions), true);
    for command in MenuCommand::secondary(recognition) {
        more.append(&item(command))
            .map_err(|error| error.to_string())?;
    }
    menu.append(&more).map_err(|error| error.to_string())?;
    menu.append(&PredefinedMenuItem::separator())
        .map_err(|error| error.to_string())?;
    menu.append(&item(MenuCommand::Close))
        .map_err(|error| error.to_string())?;
    Ok(menu)
}

/// Called on the UI thread in response to a pin's context-menu request.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn show(
    id: u64,
    locale: Locale,
    locked: bool,
    editing: bool,
    recognition: &TextRecognition,
) -> Result<(), Message> {
    use objc2::rc::Retained;

    let window = super::pin_window::find(id)?;
    let view = window.contentView().ok_or(Text::PinViewMissing)?;
    let menu = menu(id, locale, locked, editing, recognition)?;
    // SAFETY: MainThreadMarker confirms AppKit's UI thread. The retained window,
    // content view and menu stay alive throughout this synchronous tracking call.
    // Only the borrowed NSView pointer is passed; no class or ownership changes.
    unsafe { menu.show_context_menu_for_nsview(Retained::as_ptr(&view).cast(), None) };
    Ok(())
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn show(
    id: u64,
    locale: Locale,
    locked: bool,
    editing: bool,
    recognition: &TextRecognition,
) -> Result<(), Message> {
    let window = super::pin_window::find(id)?;
    let menu = menu(id, locale, locked, editing, recognition)?;
    // SAFETY: This UI-thread call uses the live pin HWND found in this process.
    // Menu events only enqueue app actions; the app cannot remove the owner
    // while this synchronous native menu tracking call is still running.
    unsafe { menu.show_context_menu_for_hwnd(window as isize, None) };
    Ok(())
}
