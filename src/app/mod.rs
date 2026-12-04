//! Shared sessions and their native and browser hosts.

use eframe::egui::Context;
use snip2pin::{
    i18n::Locale,
    settings::Preferences,
    ui::{editor as editor_view, launcher},
};

#[cfg(any(target_arch = "wasm32", test))]
#[path = "../platform/browser/app.rs"]
mod browser;
#[path = "../capture/session.rs"]
mod capture;
#[path = "../editor/panels.rs"]
mod editor;
#[path = "../editor/host.rs"]
mod editor_host;
#[cfg(not(target_arch = "wasm32"))]
#[path = "../platform/desktop/app.rs"]
mod native;
#[path = "../ocr/worker.rs"]
mod ocr;
mod session;
#[path = "../pin/session.rs"]
mod window;

#[cfg(target_arch = "wasm32")]
use browser::BrowserHost as AppHost;
#[cfg(not(target_arch = "wasm32"))]
use native::Snip2Pin as AppHost;

#[cfg(not(target_arch = "wasm32"))]
pub(super) use native::run;

#[cfg_attr(target_arch = "wasm32", idea2crate_virtual_desktop::wasm_bindgen)]
fn create_app() -> eframe::AppCreator<'static> {
    Box::new(|cc| Ok(Box::new(AppHost::from_context(cc))))
}

fn initialize_launcher(
    ctx: &Context,
    preferences: Preferences,
    system_locale: Locale,
) -> launcher::State {
    editor_view::install_annotation_painting(ctx);
    let launcher = launcher::State::new(preferences, system_locale, ctx.os());
    launcher.apply_appearance(ctx);
    launcher
}
