use snip2pin::i18n::{Locale, Message, Text};
use snip2pin::pin::MenuCommand;
use std::sync::Arc;
use tray_icon::{
    TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

#[cfg_attr(target_os = "windows", path = "../windows/tray.rs")]
#[cfg_attr(target_os = "macos", path = "../macos/tray.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/tray.rs")]
mod backend;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ShowMenu,
    Home,
    Help,
    Capture,
    ClosePins,
    UnlockPins,
    Pin { id: u64, command: MenuCommand },
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuState {
    pub locale: Locale,
    pub capture_enabled: bool,
    pub has_unlocked_pins: bool,
    pub has_locked_pins: bool,
    pub capturing: bool,
}

impl MenuState {
    pub(super) fn capture_label(self) -> &'static str {
        self.locale.text(if self.capturing {
            Text::CancelCapture
        } else {
            Text::Capture
        })
    }
}

// muda treats a single ampersand as a mnemonic, including in "Capture & pin".
fn menu_label(text: &str) -> String {
    text.replace('&', "&&")
}

pub struct Tray {
    _icon: TrayIcon,
    capture: MenuItem,
    home: MenuItem,
    help: MenuItem,
    close_pins: MenuItem,
    unlock_pins: MenuItem,
    quit: MenuItem,
    state: Option<MenuState>,
    #[cfg(target_os = "windows")]
    menu: Menu,
}

// Pin menus use the same handler even if the tray icon cannot be created.
fn install_events(callback: impl Fn(Action) + Send + Sync + 'static) -> impl Fn() {
    let callback = Arc::new(callback);
    // Only the Windows icon listener lives for the lifetime of the process.
    let requests = Arc::downgrade(&callback);
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        if let Some(action) = action(event.id.as_ref()) {
            callback(action);
        }
    })));
    move || {
        if let Some(callback) = requests.upgrade() {
            callback(Action::ShowMenu);
        }
    }
}

pub(super) fn disconnect() {
    MenuEvent::set_event_handler(None);
}

impl Tray {
    pub fn new(
        locale: Locale,
        callback: impl Fn(Action) + Send + Sync + 'static,
    ) -> Result<Self, Message> {
        let request_menu = install_events(callback);
        let menu = Menu::new();
        let item =
            |id, text, enabled| MenuItem::with_id(id, menu_label(locale.text(text)), enabled, None);
        let home = item("home", Text::Home, true);
        let help = item("help", Text::Help, true);
        let capture = item("capture", Text::Capture, true);
        let close_pins = item("close-pins", Text::ClosePins, false);
        let unlock_pins = item("unlock-pins", Text::UnlockPins, false);
        let quit = item("quit", Text::Quit, true);
        menu.append_items(&[
            &home,
            &capture,
            &close_pins,
            &unlock_pins,
            &PredefinedMenuItem::separator(),
            &help,
            &quit,
        ])
        .map_err(|error| error.to_string())?;
        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu.clone()))
            .with_tooltip(snip2pin::APP_NAME);
        let builder = backend::configure(builder, request_menu)?;
        let icon = builder.build().map_err(|error| error.to_string())?;
        Ok(Self {
            _icon: icon,
            capture,
            home,
            help,
            close_pins,
            unlock_pins,
            quit,
            state: None,
            #[cfg(target_os = "windows")]
            menu,
        })
    }

    #[cfg(not(target_os = "windows"))]
    pub fn show_menu(&self) -> Result<bool, Message> {
        // The tray host owns popup interaction.
        Ok(false)
    }

    pub fn update(&mut self, state: MenuState) {
        let previous = self.state.replace(state);
        if previous == Some(state) {
            return;
        }
        if previous.is_none_or(|old| old.locale != state.locale) {
            for (item, text) in [
                (&self.home, Text::Home),
                (&self.help, Text::Help),
                (&self.close_pins, Text::ClosePins),
                (&self.unlock_pins, Text::UnlockPins),
                (&self.quit, Text::Quit),
            ] {
                item.set_text(menu_label(state.locale.text(text)));
            }
        }
        if previous.is_none_or(|old| old.capture_label() != state.capture_label()) {
            self.capture.set_text(menu_label(state.capture_label()));
        }
        if previous.is_none_or(|old| old.capture_enabled != state.capture_enabled) {
            self.capture.set_enabled(state.capture_enabled);
        }
        if previous.is_none_or(|old| old.has_unlocked_pins != state.has_unlocked_pins) {
            self.close_pins.set_enabled(state.has_unlocked_pins);
        }
        if previous.is_none_or(|old| old.has_locked_pins != state.has_locked_pins) {
            self.unlock_pins.set_enabled(state.has_locked_pins);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn tray_icon(pixels: image::RgbaImage) -> Result<tray_icon::Icon, Message> {
    let (width, height) = pixels.dimensions();
    tray_icon::Icon::from_rgba(pixels.into_raw(), width, height)
        .map_err(|error| error.to_string().into())
}

fn action(id: &str) -> Option<Action> {
    match id {
        "home" => Some(Action::Home),
        "help" => Some(Action::Help),
        "capture" => Some(Action::Capture),
        "close-pins" => Some(Action::ClosePins),
        "unlock-pins" => Some(Action::UnlockPins),
        "quit" => Some(Action::Quit),
        _ => pin_action(id),
    }
}

fn pin_action(id: &str) -> Option<Action> {
    let (command, value) = id.split_once(':')?;
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let id = value.parse().ok()?;
    let command = MenuCommand::from_key(command)?;
    Some(Action::Pin { id, command })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_dispatch_survives_missing_icon_and_releases_windows_listener_on_exit() {
        let (send, receive) = std::sync::mpsc::channel();
        let request = install_events(move |action| send.send(action).unwrap());
        let handler = MenuEvent::set_event_handler(None).unwrap();
        handler(MenuEvent {
            id: "pin-copy:7".into(),
        });
        MenuEvent::set_event_handler(Some(handler));
        request();
        disconnect();
        request();
        assert_eq!(receive.try_recv().unwrap(), action("pin-copy:7").unwrap());
        assert_eq!(receive.try_recv().unwrap(), Action::ShowMenu);
        assert_eq!(
            receive.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        );
    }

    #[test]
    fn menu_dispatches_only_known_application_commands() {
        for (id, expected) in [
            ("home", Action::Home),
            ("help", Action::Help),
            ("capture", Action::Capture),
            ("close-pins", Action::ClosePins),
            ("unlock-pins", Action::UnlockPins),
            ("quit", Action::Quit),
        ] {
            assert_eq!(action(id), Some(expected));
        }
        assert_eq!(action("other-app"), None);
        let icon = snip2pin::icon::status().expect("symbolic tray artwork");
        assert!(icon.pixels().any(|pixel| pixel.0[3] == 0));
        assert!(icon.pixels().any(|pixel| pixel.0[3] > 0));
    }

    #[test]
    fn native_pin_menu_ids_route_only_complete_unsigned_pin_ids() {
        for (id, expected) in [
            (
                "pin-copy:42",
                Action::Pin {
                    id: 42,
                    command: snip2pin::pin::MenuCommand::Copy,
                },
            ),
            (
                "pin-copy-text:42",
                Action::Pin {
                    id: 42,
                    command: snip2pin::pin::MenuCommand::CopyText,
                },
            ),
            (
                "pin-retry-text:42",
                Action::Pin {
                    id: 42,
                    command: snip2pin::pin::MenuCommand::RetryText,
                },
            ),
            (
                "pin-close:42",
                Action::Pin {
                    id: 42,
                    command: snip2pin::pin::MenuCommand::Close,
                },
            ),
            (
                "pin-lock:42",
                Action::Pin {
                    id: 42,
                    command: snip2pin::pin::MenuCommand::ToggleLock,
                },
            ),
            (
                "pin-restore:42",
                Action::Pin {
                    id: 42,
                    command: snip2pin::pin::MenuCommand::RestoreSize,
                },
            ),
            (
                "pin-copy:18446744073709551615",
                Action::Pin {
                    id: u64::MAX,
                    command: snip2pin::pin::MenuCommand::Copy,
                },
            ),
        ] {
            assert_eq!(action(id), Some(expected));
        }
        for id in [
            "pin-copy:",
            "pin-close:",
            "pin-copy:-1",
            "pin-copy:+1",
            "pin-copy:1:2",
            "pin-close:18446744073709551616",
            "pin-lock:",
            "pin-lock:-1",
            "pin-lock:18446744073709551616",
            "pin-copy: 42",
            "other:42",
            "pin-copy:４２",
        ] {
            assert_eq!(action(id), None, "ignore malformed menu ID {id}");
        }
    }
}
