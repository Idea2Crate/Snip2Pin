//! Snip2Pin's shared application code.
extern crate self as snip2pin;

#[path = "platform/identity.rs"]
mod identity;
pub use identity::{APP_ID, APP_NAME, LOCAL_DEV};

pub const HELP_URL: &str = match option_env!("SNIP2PIN_HELP_URL") {
    Some(url) => url,
    None => concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/HEAD/README.md"),
};
/// Stable backend identity, independent of the UI language.
pub const SELECTION_WINDOW_TITLE: &str = "Snip2Pin · 框选";

#[path = "platform/keyboard.rs"]
mod keyboard;

pub mod capture;
pub mod editor;
pub mod geometry;
pub mod i18n;
pub mod icon;
#[cfg(any(target_arch = "wasm32", target_os = "windows", target_os = "linux"))]
pub mod ocr;
pub mod permission;
pub mod pin;
pub mod settings;
pub mod ui;
