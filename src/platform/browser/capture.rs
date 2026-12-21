use super::{BrowserHost, PinHost};
use crate::app::capture::{
    self, CaptureHost, CaptureIntent, SelectionOutcome, consume_escape, resolve_selection,
};
use crate::app::session::{EditExit, EditorHost};
use eframe::egui;
use idea2crate_virtual_desktop::desktop::{
    CaptureError, CaptureRequest, CapturedDesktop, request_capture,
};
use snip2pin::{
    capture::{CaptureSurface, WindowBounds},
    i18n::{Message, Text},
    ui::{overlay, pin as pin_view, tooltip},
};

pub(super) type CapturePhase = capture::CapturePhase<CaptureRequest, overlay::Selection>;

impl CaptureHost for BrowserHost {
    fn capture_intent(&self, ctx: &egui::Context) -> CaptureIntent {
        self.capture_phase
            .intent(self.session.launcher.recording.blocks_input(ctx))
    }

    fn begin_desktop_capture(&mut self, ctx: &egui::Context) {
        self.end_editor(EditExit::Cancel, ctx);
        self.capture_phase = match request_capture(ctx) {
            Ok(readback) => CapturePhase::Reading(readback),
            Err(error) => {
                self.session.message = Some(capture_message(error));
                ctx.request_repaint();
                return;
            }
        };
        tooltip::begin_capture(ctx);
        self.capture_focus = self.focused_pin(ctx);
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        self.session.pins.forget_input(ctx);
        self.session.message = None;
        pin_view::MenuInput::close(ctx);
        self.unlock_hint = None;
    }

    fn cancel_desktop_capture(&mut self, ctx: &egui::Context) {
        self.finish_capture(ctx);
    }
}

impl BrowserHost {
    pub(super) fn receive_capture(&mut self, ctx: &egui::Context) {
        let CapturePhase::Reading(readback) = &self.capture_phase else {
            return;
        };
        if consume_escape(ctx) {
            self.finish_capture(ctx);
            return;
        }
        match readback.poll(ctx) {
            Some(Ok(CapturedDesktop { pixels, windows })) => {
                self.capture_phase = CapturePhase::Selecting(overlay::Selection::new(
                    ctx,
                    pixels,
                    CaptureSurface::composited(self.desktop_layout.bounds),
                    windows.into_iter().rev().map(WindowBounds::from),
                ));
            }
            Some(Err(error)) => {
                self.finish_capture(ctx);
                self.session.message = Some(capture_message(error));
            }
            None => {}
        }
    }

    pub(super) fn show_capture(&mut self, ctx: &egui::Context) -> bool {
        let CapturePhase::Selecting(selection) = &mut self.capture_phase else {
            return false;
        };
        let bounds = self.desktop_layout.bounds;
        let Some(action) = overlay::show_embedded(ctx, bounds, selection) else {
            return true;
        };
        let outcome = resolve_selection(action, |rect| selection.crop(rect));
        if matches!(outcome, SelectionOutcome::Activate) {
            return true;
        }
        self.finish_capture(ctx);
        if let SelectionOutcome::Pin(crop) = outcome {
            let id = self
                .session
                .pins
                .add_capture(ctx, crop, bounds, 1.0, |_, initial| initial);
            self.transfer_pin_image(id, false, ctx);
        }
        true
    }

    pub(super) fn finish_capture(&mut self, ctx: &egui::Context) {
        tooltip::resume_on_move(ctx);
        self.capture_phase.finish(Some(ctx));
        if let Some(id) = self
            .capture_focus
            .take()
            .filter(|id| self.session.pins.contains_key(id))
        {
            super::focus_pin(ctx, id);
        }
    }
}

fn capture_message(error: CaptureError) -> Message {
    match error {
        CaptureError::Empty => Text::EmptyCapture.into(),
        CaptureError::TextureLimit(limit) => Text::TextureLimit.with(limit),
        CaptureError::ReadbackFailed => Text::CaptureReadbackFailed.into(),
    }
}
