//! Public library interfaces with the native extensions available on each target.
mod identity;
pub use identity::{APP_ID, APP_NAME, LOCAL_DEV};
pub(crate) mod keyboard;
pub(crate) mod tooltip;

#[path = "../capture/mod.rs"]
mod pixels;
#[path = "../settings.rs"]
mod preferences;

#[cfg(any(target_arch = "wasm32", target_os = "windows", target_os = "linux"))]
#[path = "../ocr/mod.rs"]
pub mod ocr;

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    pub(super) mod capture;
    pub(super) mod settings;
}

pub mod capture {
    #[cfg(not(target_arch = "wasm32"))]
    pub use super::desktop::capture::{
        DESKTOP_UNITS, Display, Snapshot, Worker, capture_permission, desktop, displays,
    };
    pub use super::pixels::{CaptureSurface, WindowBounds, crop};
}

pub mod settings {
    #[cfg(not(target_arch = "wasm32"))]
    pub use super::desktop::settings::path;
    pub use super::preferences::{Binding, Icon, Preferences, Theme};
}
