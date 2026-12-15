//! Present shared editor panels in the virtual window host.
use super::*;
use snip2pin::editor::EditorPlacement;

impl EditorHost for BrowserHost {
    type Window = Rect;

    fn session(&mut self) -> &mut AppSession<Rect> {
        &mut self.session
    }

    fn editor_blocked(&self) -> bool {
        self.capture_phase.blocks_input()
    }

    fn select_pin(&mut self, id: u64, ctx: &egui::Context) {
        if self.session.pins.contains_key(&id) {
            focus_pin(ctx, id);
        }
    }

    fn resize_editor_pin(&mut self, id: u64, resize: pin::Zoom, ctx: &egui::Context) {
        if let Some(pin) = self.session.pins.get(&id).filter(|pin| !pin.locked()) {
            pin.apply_zoom(ctx, id, &[resize]);
        }
    }
}

impl BrowserHost {
    pub(super) fn show_editor(&mut self, ctx: &egui::Context, bounds: Rect) {
        let Some(panels) = &mut self.session.editing else {
            return;
        };
        let Some(pin) = self.session.pins.get(&panels.id) else {
            return;
        };
        let placement = EditorPlacement::new(pin.bounds(ctx, panels.id), &[bounds], 1.0);
        let observed_toolbar =
            ctx.input(|input| input.raw.viewports.get(&panels.viewport())?.inner_rect);
        let events = self.window_actions.clone();
        panels.show(
            ctx,
            placement,
            observed_toolbar,
            &mut self.session.message,
            move |action, ctx| {
                events.lock().push(WindowAction::Pin(action));
                ctx.request_repaint_of(ViewportId::ROOT);
            },
        );
    }
}
