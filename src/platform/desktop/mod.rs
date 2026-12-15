//! Desktop entry points. The selected system owns OS APIs and coordinate conventions.
use eframe::egui;
use snip2pin::capture::{DESKTOP_UNITS, Display};
use snip2pin::i18n::Message;
use std::sync::Arc;

#[cfg_attr(target_os = "macos", path = "../macos/desktop.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/desktop.rs")]
#[cfg_attr(target_os = "windows", path = "../windows/desktop.rs")]
mod system;
pub use system::*;

#[cfg(not(target_os = "macos"))]
mod standard;
#[cfg(not(target_os = "macos"))]
pub use standard::*;

#[cfg(not(target_os = "windows"))]
pub fn reveal_screen_layers() -> Result<(), Message> {
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn conceal_screen_layers() -> Result<(), Message> {
    Ok(())
}

pub mod shortcuts;

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub mod pin_menu;

pub mod pin_window;

/// Convert the native viewport's observed coordinates at the desktop seam.
pub fn pin_input_space(ui: &egui::Ui) -> snip2pin::ui::pin::InputSpace {
    snip2pin::ui::pin::InputSpace {
        origin: ui.input(|input| input.viewport().inner_rect.map(|rect| rect.min)),
        scale: match DESKTOP_UNITS {
            snip2pin::pin::DesktopUnits::Points => ui.ctx().zoom_factor(),
            snip2pin::pin::DesktopUnits::Pixels => ui.ctx().pixels_per_point(),
        },
    }
}

pub mod clipboard;

#[cfg(target_os = "macos")]
#[path = "../macos/ocr.rs"]
pub mod ocr;

#[cfg(all(
    test,
    any(target_os = "macos", target_os = "windows", target_os = "linux")
))]
#[path = "../../app/tests/ocr.rs"]
pub(crate) mod ocr_tests;

pub mod pin_zoom;

#[cfg_attr(target_os = "macos", path = "../macos/quit_prompt.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/quit_prompt.rs")]
#[cfg_attr(target_os = "windows", path = "../windows/quit_prompt.rs")]
pub mod quit_prompt;

#[cfg(target_os = "macos")]
#[path = "../macos/drag.rs"]
pub mod macos_drag;

#[cfg(any(target_os = "windows", target_os = "linux"))]
mod work_area;

#[cfg(target_os = "macos")]
#[path = "../macos/window.rs"]
mod macos;

pub mod home_window;

#[cfg(target_os = "macos")]
#[path = "../macos/icon.rs"]
pub mod macos_icon;

#[cfg(target_os = "macos")]
#[path = "../macos/access.rs"]
pub mod macos_access;

#[cfg(target_os = "macos")]
#[path = "../macos/displays.rs"]
pub mod macos_displays;

/// Query usable bounds in native desktop units, in the input display order.
pub fn pin_work_areas(displays: &[Display]) -> Vec<egui::Rect> {
    let bounds: Vec<_> = displays.iter().map(Display::desktop_bounds).collect();
    if bounds.is_empty() {
        return bounds;
    }
    work_areas(displays, bounds)
}

pub fn set_app_icon(
    ctx: &egui::Context,
    variant: snip2pin::icon::Variant,
    data: Arc<egui::IconData>,
) -> Result<(), Message> {
    let viewports = ctx.input(|input| input.raw.viewports.keys().copied().collect::<Vec<_>>());
    for viewport in viewports {
        ctx.send_viewport_cmd_to(viewport, egui::ViewportCommand::Icon(Some(data.clone())));
    }
    update_icon(variant)
}

pub fn install_fonts(ctx: &egui::Context) {
    for path in system::CJK_FONTS {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "system-cjk".into(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                family.insert(0, "system-cjk".into());
            }
            ctx.set_fonts(fonts);
            break;
        }
    }
}

#[cfg(test)]
mod selection_grid_tests {
    #[test]
    fn source_density_selects_native_steps_without_native_services() {
        use eframe::egui::{Color32, ColorImage};
        use snip2pin::capture::{Display, Snapshot};
        use std::sync::Arc;

        let mut snapshot = Snapshot {
            display: Display {
                id: 0,
                origin: [0.0, 0.0],
                size: [960.0, 600.0],
                scale: 1.0,
            },
            pixels: Arc::new(ColorImage::filled([960, 600], Color32::BLACK)),
            windows: Arc::from([]),
        };
        for (size, mac_step) in [
            ([480.0, 300.0], [2, 2]),
            ([480.0, 200.0], [2, 3]),
            ([680.0, 420.0], [1, 1]),
            ([0.0, f32::NAN], [1, 1]),
        ] {
            snapshot.display.size = size;
            let expected = if cfg!(target_os = "macos") {
                mac_step
            } else {
                [1, 1]
            };
            assert_eq!(super::selection_pixel_step(&snapshot), expected);
        }
    }
}
