use std::sync::{Arc, Mutex};

use eframe::egui::{Context, Id};

use crate::platform;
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
        #[cfg(target_os = "windows")]
        platform::show_startup_error(&error.to_string());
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
    #[cfg(target_os = "macos")]
    if action.as_deref() == Some("--check-installation") {
        platform::macos_access::check_installation()?;
        println!(
            "Installation identity and registration verified: {}",
            snip2pin::APP_ID
        );
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if action.as_deref() == Some("--check-identity-migration") {
        let target = arguments
            .next()
            .ok_or("--check-identity-migration needs an application path")?;
        platform::macos_access::check_identity_migration(std::path::Path::new(&target))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if action.as_deref() == Some("--selected-icon") {
        println!(
            "{}",
            match platform::macos_icon::selected_variant()? {
                snip2pin::icon::Variant::Line => "line",
                snip2pin::icon::Variant::Metal => "metal",
            }
        );
        return Ok(());
    }
    let background = action.as_deref() == Some("--background");
    let options = startup_options(background)?;
    let relaunch = Relaunch::default();
    let relaunch_request = relaunch.clone();
    let create_app = super::super::create_app();
    eframe::run_native(
        snip2pin::APP_NAME,
        platform::window_options(options),
        Box::new(move |cc| {
            cc.egui_ctx
                .data_mut(|data| data.insert_temp(Id::unique(RELAUNCH), relaunch_request));
            create_app(cc)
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
    Ok(eframe::NativeOptions {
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
            .with_icon(startup_window_icon()?)
            .with_resizable(true),
        centered: true,
        ..Default::default()
    })
}

#[cfg(target_os = "macos")]
fn startup_window_icon() -> Result<eframe::egui::IconData, snip2pin::i18n::Message> {
    // eframe treats Some(empty) as "keep the bundle icon". None would install
    // its own fallback. Runtime choices use our owned-buffer AppKit adapter.
    Ok(eframe::egui::IconData::default())
}

#[cfg(not(target_os = "macos"))]
fn startup_window_icon() -> Result<eframe::egui::IconData, snip2pin::i18n::Message> {
    Ok(eframe::egui::IconData {
        rgba: snip2pin::icon::render(snip2pin::icon::Variant::Line, snip2pin::icon::WINDOW_SIZE)?
            .into_raw(),
        width: snip2pin::icon::WINDOW_SIZE,
        height: snip2pin::icon::WINDOW_SIZE,
    })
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

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_startup_preserves_the_bundle_icon_until_the_native_preference_update() {
        let icon = super::startup_window_icon().expect("startup icon");
        assert_eq!(
            icon,
            eframe::egui::IconData::default(),
            "a nonempty startup icon schedules an eframe Dock override before preferences apply"
        );
    }
}
