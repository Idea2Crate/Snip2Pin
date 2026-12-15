//! Select the executable host and its services at the application boundary.
pub(crate) mod ocr;

#[cfg(any(target_arch = "wasm32", test))]
#[path = "browser/app.rs"]
mod browser;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
#[path = "desktop/app.rs"]
mod native;
#[cfg(not(target_arch = "wasm32"))]
#[path = "desktop/startup.rs"]
pub(crate) mod startup;
#[cfg(not(target_arch = "wasm32"))]
#[path = "desktop/tray.rs"]
pub(crate) mod tray;

#[cfg(target_arch = "wasm32")]
use browser::BrowserHost as AppHost;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::*;
#[cfg(not(target_arch = "wasm32"))]
use native::Snip2Pin as AppHost;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::run;

#[cfg_attr(target_arch = "wasm32", idea2crate_virtual_desktop::wasm_bindgen)]
fn create_app() -> eframe::AppCreator<'static> {
    Box::new(|cc| Ok(Box::new(AppHost::from_context(cc))))
}
