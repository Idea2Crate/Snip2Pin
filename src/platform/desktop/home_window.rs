//! Native startup and Home presentation. Child capture windows retain their own settings.
use eframe::egui::{self, ViewportCommand, ViewportId};
use snip2pin::i18n::Message;

#[cfg_attr(target_os = "macos", path = "../macos/home_window.rs")]
#[cfg_attr(target_os = "windows", path = "../windows/home_window.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/home_window.rs")]
mod backend;

pub struct Native;

pub trait HomeWindowBackend {
    fn handle_command(
        _action: Option<&str>,
        _arguments: &mut impl Iterator<Item = String>,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        Ok(false)
    }

    fn show_startup_error(_error: &str) {}

    fn configure(_options: &mut eframe::NativeOptions, _background: bool) {}

    fn bind_monitors(_: &eframe::CreationContext<'_>) {}

    fn sync_displays<'a>(
        _: &egui::Context,
        _: impl IntoIterator<Item = &'a mut snip2pin::capture::Display>,
    ) {
    }

    fn defer_icon_update(_: &egui::Context, _: &snip2pin::settings::Preferences) -> bool {
        false
    }

    fn startup_window_icon() -> Result<egui::IconData, Message> {
        use snip2pin::icon::{Variant, WINDOW_SIZE, render};
        Ok(egui::IconData {
            rgba: render(Variant::Line, WINDOW_SIZE)?.into_raw(),
            width: WINDOW_SIZE,
            height: WINDOW_SIZE,
        })
    }

    fn prepare_background(_ctx: &egui::Context) {}

    fn activate() -> Result<(), Message> {
        Ok(())
    }
}

pub fn prepare(ctx: &egui::Context) {
    Native::prepare_background(ctx);
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Decorations(true));
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::MousePassthrough(false));
}
