use std::sync::{Arc, Mutex};

use eframe::egui::{Context, Id};

use crate::platform::home_window::{HomeWindowBackend, Native};
use snip2pin::ui;

pub(super) type Relaunch = Arc<Mutex<Option<std::process::Command>>>;
const RELAUNCH: &str = "snip2pin-native-relaunch";

pub(super) fn take_relaunch(ctx: &Context) -> Relaunch {
    ctx.data_mut(|data| data.remove_temp(Id::unique(RELAUNCH)))
        .unwrap_or_default()
}

pub(crate) fn run() {
    if let Err(error) = launch() {
        eprintln!("{}: {error}", snip2pin::APP_NAME);
        Native::show_startup_error(&error.to_string());
        std::process::exit(1);
    }
}

fn launch() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let action = arguments.next();
    if action.as_deref() == Some("--version") {
        if arguments.next().as_deref() == Some("--app-id") {
            println!("{}", snip2pin::APP_ID);
        } else {
            println!("{} {}", snip2pin::APP_NAME, env!("CARGO_PKG_VERSION"));
        }
        return Ok(());
    }
    if Native::handle_command(action.as_deref(), &mut arguments)? {
        return Ok(());
    }
    let background = action.as_deref() == Some("--background");
    let options = startup_options(background)?;
    let relaunch = Relaunch::default();
    let relaunch_request = relaunch.clone();
    let create_app = super::super::create_app();
    eframe::run_native(
        snip2pin::APP_NAME,
        options,
        Box::new(move |cc| {
            cc.egui_ctx
                .data_mut(|data| data.insert_temp(Id::unique(RELAUNCH), relaunch_request));
            let app = create_app(cc)?;
            // A failed warm-up must not prevent launch or the first real request.
            let _ = std::thread::Builder::new()
                .name("Snip2Pin OCR warm-up".into())
                .spawn(super::super::ocr::warm_up);
            Ok(app)
        }),
    )?;
    if let Some(mut command) = relaunch
        .lock()
        .map_err(|_| snip2pin::i18n::Message::from(snip2pin::i18n::Text::RestartError))?
        .take()
    {
        command.spawn()?;
    }
    Ok(())
}

fn startup_options(background: bool) -> Result<eframe::NativeOptions, snip2pin::i18n::Message> {
    let mut options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(snip2pin::APP_NAME)
            .with_app_id(snip2pin::APP_ID)
            .with_inner_size(ui::style::LAUNCHER.window)
            .with_window_level(eframe::egui::WindowLevel::Normal)
            .with_transparent(true)
            // Bootstrap transparent capture viewports before hiding the root;
            // eframe cannot create child windows in a logic-only hidden pass.
            .with_decorations(!background)
            .with_has_shadow(!background)
            .with_active(!background)
            .with_mouse_passthrough(background)
            .with_icon(Native::startup_window_icon()?)
            .with_resizable(true),
        centered: true,
        ..Default::default()
    };
    Native::configure(&mut options, background);
    Ok(options)
}

#[cfg(test)]
mod tests {
    #[test]
    fn home_startup_uses_normal_window_level() {
        for background in [false, true] {
            let options = super::startup_options(background).expect("native options");
            assert_eq!(options.viewport.resizable, Some(true));
            assert_eq!(
                options.viewport.window_level,
                Some(eframe::egui::WindowLevel::Normal)
            );
        }
    }
}
