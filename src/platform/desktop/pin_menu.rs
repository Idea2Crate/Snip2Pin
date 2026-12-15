//! Native context menus use the current pointer and the owning pin window.
use eframe::egui::os::OperatingSystem;
use snip2pin::{
    i18n::{Locale, Message, Text},
    pin::{MenuCommand, TextRecognition},
};
use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu, accelerator::Accelerator};

#[cfg_attr(target_os = "macos", path = "../macos/pin_menu.rs")]
#[cfg_attr(target_os = "windows", path = "../windows/pin_menu.rs")]
mod backend;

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
pub fn show(
    id: u64,
    locale: Locale,
    locked: bool,
    editing: bool,
    recognition: &TextRecognition,
) -> Result<(), Message> {
    backend::show(id, || menu(id, locale, locked, editing, recognition))
}
