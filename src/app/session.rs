//! Long-lived application state used by both window hosts.
use super::{editor::Panels, ocr, window::PinSession};
use egui::Context;
use snip2pin::{
    i18n::Message,
    pin::RecognitionWorker,
    ui::{
        launcher,
        pin::{self, Action},
    },
};

pub(crate) struct AppSession<W> {
    pub(crate) launcher: launcher::State,
    pub(crate) pins: PinSession<W>,
    pub(crate) editing: Option<Panels>,
    pub(crate) message: Option<Message>,
    pub(crate) recognition: RecognitionWorker<ocr::Worker>,
}

impl<W> AppSession<W> {
    pub(crate) fn new(launcher: launcher::State, message: Option<Message>) -> Self {
        Self {
            launcher,
            pins: PinSession::default(),
            editing: None,
            message,
            recognition: RecognitionWorker::ready(ocr::Worker::default()),
        }
    }

    /// Recheck input ownership when consuming a pin action. Existing windows
    /// can still be copied or closed during capture, and recovery remains available.
    pub(crate) fn route_pin_action(
        &self,
        ctx: &Context,
        action: Action,
        capturing: bool,
    ) -> Option<(Action, bool)> {
        if self.launcher.recording.blocks_input(ctx)
            || (capturing
                && !matches!(
                    action,
                    Action::ClosePin(_)
                        | Action::UnlockAll
                        | Action::TransferImage { cut: false, .. }
                ))
        {
            return None;
        }
        Some(match pin::editor_clipboard_action(ctx, &action) {
            Some(editor) => (editor, true),
            None => (action, false),
        })
    }

    pub(crate) fn editing_pin(&self) -> Option<u64> {
        self.editing.as_ref().map(|panels| panels.id)
    }

    pub(crate) fn update_recognition(&mut self, ctx: &Context, can_start: bool) {
        self.pins
            .update_recognition(ctx, &mut self.recognition, can_start);
    }
}
