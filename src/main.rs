#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![cfg_attr(target_arch = "wasm32", no_main)]

mod app;
#[cfg(not(target_arch = "wasm32"))]
mod platform;
#[cfg(not(target_arch = "wasm32"))]
#[path = "platform/desktop/startup.rs"]
mod startup;
#[cfg(not(target_arch = "wasm32"))]
#[path = "platform/desktop/tray.rs"]
mod tray;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    app::run();
}
