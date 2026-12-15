//! Host-independent application sessions and viewport presentation.

use eframe::egui::Context;
use snip2pin::{
    i18n::Locale,
    settings::Preferences,
    ui::{editor as editor_view, launcher},
};

pub(crate) mod capture;
pub(crate) mod editor;
pub(crate) mod ocr;
pub(crate) mod pins;
pub(crate) mod session;

pub(crate) fn initialize_ui(
    ctx: &Context,
    preferences: Preferences,
    system_locale: Locale,
) -> launcher::State {
    editor_view::install_annotation_painting(ctx);
    pins::track_clipboard(ctx);
    let launcher = launcher::State::new(preferences, system_locale, ctx.os());
    launcher.apply_appearance(ctx);
    launcher
}
