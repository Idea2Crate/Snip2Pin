//! Bind shared editor panels to native image windows.
use super::*;
use snip2pin::editor::EditorPlacement;

pub(super) use crate::app::editor::{observe_viewport, observed_content_size};

impl EditorHost for Snip2Pin {
    type Window = NativeWindow;

    fn editor_session(&mut self) -> &mut AppSession<NativeWindow> {
        &mut self.session
    }

    fn editor_blocked(&self) -> bool {
        self.phase.blocks_input() || self.quit_confirmation.is_some() || self.exiting
    }

    fn focus_editor_pin(&mut self, id: u64, ctx: &egui::Context) {
        self.select_pin(id, ctx);
    }

    fn resize_editor_pin(&mut self, id: u64, resize: pin::Zoom, ctx: &egui::Context) {
        self.apply_pin_zoom(id, &[resize], None, ctx);
    }

    fn configure_editor_window(
        &mut self,
        id: u64,
        editing: bool,
        ctx: &egui::Context,
    ) -> Result<(), Message> {
        if editing {
            self.close_pin_menu(ctx);
        }
        #[cfg(target_os = "macos")]
        if editing {
            if !self.uses_test_fixtures() {
                platform::set_pin_locked(id, true, &mut self.editor_lock)?;
            }
        } else if let Some(limits) = self.editor_lock.take()
            && self.session.pins.contains_key(&id)
        {
            platform::set_pin_locked(id, false, &mut Some(limits))?;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = id;
        Ok(())
    }
}

impl Snip2Pin {
    pub(super) fn show_editor(&mut self, ctx: &egui::Context) {
        let Some(panels) = self.session.editing.as_mut() else {
            return;
        };
        let Some(pin) = self.session.pins.get(&panels.id) else {
            return;
        };
        let zoom = ctx.zoom_factor();
        let source = observed_pin_bounds(ctx, panels.id);
        let (observed_toolbar, palette_scale) = ctx.input(|input| {
            let viewports = &input.raw.viewports;
            let palette = viewports.get(&panels.viewport());
            let scale = palette
                .and_then(|viewport| viewport.native_pixels_per_point)
                .or_else(|| viewports.get(&pin_id(panels.id))?.native_pixels_per_point)
                .unwrap_or(pin.window.display_scale);
            (palette.and_then(|viewport| viewport.inner_rect), scale)
        });
        let units = zoom * DESKTOP_UNITS.per_point(palette_scale);
        let placement =
            source.and_then(|image| EditorPlacement::new(image, &pin.window.work_areas, units));
        let events = self.sender.clone();
        panels.show(
            ctx,
            placement,
            observed_toolbar,
            &mut self.session.message,
            move |action, ctx| dispatch_pin(action, &events, ctx),
        );
    }
}
