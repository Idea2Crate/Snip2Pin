use super::{HomeWindowBackend, Native};
use crate::platform;
use eframe::egui::{self, ViewportCommand, ViewportId};
use snip2pin::i18n::Message;
use winit::platform::macos::EventLoopBuilderExtMacOS;

impl HomeWindowBackend for Native {
    fn handle_command(
        action: Option<&str>,
        arguments: &mut impl Iterator<Item = String>,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        if action == Some("--check-installation") {
            platform::macos_access::check_installation()?;
            println!(
                "Installation identity and registration verified: {}",
                snip2pin::APP_ID
            );
            return Ok(true);
        }
        if action == Some("--check-identity-migration") {
            let target = arguments
                .next()
                .ok_or("--check-identity-migration needs an application path")?;
            platform::macos_access::check_identity_migration(std::path::Path::new(&target))?;
            return Ok(true);
        }
        if action == Some("--selected-icon") {
            println!(
                "{}",
                match platform::macos_icon::selected_variant()? {
                    snip2pin::icon::Variant::Line => "line",
                    snip2pin::icon::Variant::Metal => "metal",
                }
            );
            return Ok(true);
        }
        Ok(false)
    }

    fn configure(options: &mut eframe::NativeOptions, background: bool) {
        if background {
            options.event_loop_builder = Some(Box::new(|builder| {
                builder.with_activate_ignoring_other_apps(false);
            }));
        }
    }

    fn defer_icon_update(
        ctx: &egui::Context,
        preferences: &snip2pin::settings::Preferences,
    ) -> bool {
        use snip2pin::settings::{Icon, Theme};
        // Preserve the bundle icon until a theme event arrives.
        preferences.icon == Icon::Auto
            && preferences.theme == Theme::System
            && ctx.system_theme().is_none()
    }

    fn startup_window_icon() -> Result<egui::IconData, Message> {
        // Some(empty) preserves the bundle icon until the native preference update.
        Ok(egui::IconData::default())
    }

    fn prepare_background(ctx: &egui::Context) {
        // The shared GL config needs alpha for capture layers. Restore AppKit's
        // window background only on Home once it leaves transparent bootstrap.
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Transparent(false));
    }

    fn activate() -> Result<(), Message> {
        // Showing Home may make it key before egui-winit requests focus.
        super::super::macos::activate_application()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn macos_startup_preserves_the_bundle_icon_until_the_native_preference_update() {
        use super::{HomeWindowBackend, Native};
        let icon = Native::startup_window_icon().expect("startup icon");
        assert_eq!(
            icon,
            eframe::egui::IconData::default(),
            "a nonempty startup icon schedules an eframe Dock override before preferences apply"
        );
    }
}
