//! Snip2Pin's shared application code.
extern crate self as snip2pin;

#[path = "platform/library.rs"]
mod platform;
pub use platform::*;

pub const HELP_URL: &str = match option_env!("SNIP2PIN_HELP_URL") {
    Some(url) => url,
    None => concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/HEAD/README.md"),
};
/// Stable backend identity, independent of the UI language.
pub const SELECTION_WINDOW_TITLE: &str = "Snip2Pin · 框选";

pub mod editor;
pub mod geometry;
pub mod i18n;
pub mod icon;
pub mod permission;
pub mod pin;
pub mod ui;
