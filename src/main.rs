#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![cfg_attr(target_arch = "wasm32", no_main)]

mod app;
mod platform;

#[cfg(not(target_arch = "wasm32"))]
use platform::{run as main, startup, tray};
