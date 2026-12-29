//! Shared capture requests, cancellation and selection results.
use egui::Context;
use snip2pin::{
    geometry::PixelRect,
    pin::CaptureCrop,
    ui::{launcher::CaptureState, overlay},
};

pub(crate) enum CapturePhase<R, S> {
    Idle,
    Reading(R),
    Selecting(S),
    /// An embedded selection shares its final input frame with the application.
    FinishedInFrame(u64),
}

pub(crate) enum CaptureIntent {
    Start,
    Cancel,
    Ignore,
}

/// Application capture commands share a lifecycle. Hosts supply readback and
/// release the input owned by their capture surfaces.
pub(crate) trait CaptureHost {
    fn capture_intent(&self, ctx: &Context) -> CaptureIntent;
    fn begin_desktop_capture(&mut self, ctx: &Context);
    fn cancel_desktop_capture(&mut self, ctx: &Context);

    fn capture_command(&mut self, ctx: &Context) {
        self.capture_after(ctx, || {});
    }

    fn capture_after(&mut self, ctx: &Context, before_start: impl FnOnce()) {
        match self.capture_intent(ctx) {
            CaptureIntent::Start => {
                before_start();
                self.begin_desktop_capture(ctx);
            }
            CaptureIntent::Cancel => self.cancel_desktop_capture(ctx),
            CaptureIntent::Ignore => {}
        }
    }
}

pub(crate) enum SelectionOutcome {
    Activate,
    Cancel,
    Pin(CaptureCrop),
}

/// Resolve a selection while its source pixels still belong to the capture.
pub(crate) fn resolve_selection(
    action: overlay::Action,
    crop: impl FnOnce(PixelRect) -> Option<CaptureCrop>,
) -> SelectionOutcome {
    match action {
        overlay::Action::Activate => SelectionOutcome::Activate,
        overlay::Action::Cancel => SelectionOutcome::Cancel,
        overlay::Action::Select(rect) => {
            crop(rect).map_or(SelectionOutcome::Cancel, SelectionOutcome::Pin)
        }
    }
}

impl<R, S> CapturePhase<R, S> {
    pub(crate) fn intent(&self, recording: bool) -> CaptureIntent {
        match self.controls() {
            CaptureState::Capturing => CaptureIntent::Cancel,
            CaptureState::Idle if !recording => CaptureIntent::Start,
            _ => CaptureIntent::Ignore,
        }
    }

    pub(crate) fn active(&self) -> bool {
        matches!(self, Self::Reading(_) | Self::Selecting(_))
    }

    pub(crate) fn blocks_input(&self) -> bool {
        !matches!(self, Self::Idle)
    }

    pub(crate) fn controls(&self) -> CaptureState {
        match self {
            Self::Idle => CaptureState::Idle,
            Self::Reading(_) => CaptureState::Capturing,
            Self::Selecting(_) | Self::FinishedInFrame(_) => CaptureState::Busy,
        }
    }

    pub(crate) fn begin_frame(&mut self, ctx: &Context) {
        if matches!(self, Self::FinishedInFrame(frame) if *frame != ctx.cumulative_frame_nr()) {
            *self = Self::Idle;
        }
    }

    /// Embedded overlays must consume the last frame before releasing input.
    /// Independent native windows can release it immediately.
    pub(crate) fn finish(&mut self, shared_frame: Option<&Context>) {
        if let Some(ctx) = shared_frame {
            if self.active() {
                *self = Self::FinishedInFrame(ctx.cumulative_frame_nr());
                ctx.request_repaint();
            }
        } else {
            *self = Self::Idle;
        }
    }
}

pub(crate) fn consume_escape(ctx: &Context) -> bool {
    ctx.input_mut(|input| {
        let count = input.events.len();
        input.events.retain(|event| {
            !matches!(
                event,
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                }
            )
        });
        input.events.len() != count
    })
}
