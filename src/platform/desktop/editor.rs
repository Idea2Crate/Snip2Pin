//! Bind shared editor panels to native image windows.
use super::*;
use snip2pin::editor::EditorPlacement;

pub(super) use crate::app::editor::observed_content_size;

impl EditorHost for Snip2Pin {
    type Window = NativeWindow;

    fn session(&mut self) -> &mut AppSession<NativeWindow> {
        &mut self.session
    }

    fn editor_blocked(&self) -> bool {
        self.phase.blocks_input() || self.quit_confirmation.is_some() || self.exiting
    }

    fn select_pin(&mut self, id: u64, ctx: &egui::Context) {
        self.activate_pin(id, platform::pin_window::Activation::Locate, ctx);
    }

    fn resize_editor_pin(&mut self, id: u64, resize: pin::Zoom, ctx: &egui::Context) {
        self.apply_pin_zoom(id, &[resize], None, ctx);
    }

    fn constrain_pin(&mut self, id: u64, locked: bool, ctx: &egui::Context) -> Result<(), Message> {
        let isolated = self.uses_test_fixtures();
        let Some(pin) = self.session.pins.get_mut(&id) else {
            return Ok(());
        };
        pin.window
            .presentation
            .set_locked(ctx, id, locked, isolated)
    }
}

impl Snip2Pin {
    pub(super) fn show_editor(&mut self, ctx: &egui::Context) {
        let events = self.sender.clone();
        self.session.show_editor(
            ctx,
            |panels, pin| {
                let image = observed_pin_bounds(ctx, panels.id)?;
                let scale = ctx.input(|input| {
                    let viewports = &input.raw.viewports;
                    viewports
                        .get(&panels.viewport())
                        .and_then(|toolbar| toolbar.native_pixels_per_point)
                        .or_else(|| viewports.get(&pin_id(panels.id))?.native_pixels_per_point)
                        .unwrap_or(pin.window.display_scale)
                });
                let units = ctx.zoom_factor() * DESKTOP_UNITS.per_point(scale);
                EditorPlacement::new(image, &pin.window.work_areas, units)
            },
            move |action, ctx| dispatch_pin(action, &events, ctx),
        );
    }
}
