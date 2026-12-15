//! Long-lived application state used by both window hosts.
use super::{
    editor::Panels,
    editor_host::EditorHost,
    ocr,
    window::{PinSession, PinWindow, pin_id},
};
use egui::{ColorImage, Context, Pos2, ViewportId};
use snip2pin::{
    i18n::Message,
    pin::{ImageTextSelection, RecognitionWorker, Zoom},
    ui::{
        launcher,
        pin::{self, Action},
    },
};
use std::sync::Arc;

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

    pub(crate) fn editing_pin(&self) -> Option<u64> {
        self.editing.as_ref().map(|panels| panels.id)
    }

    pub(crate) fn update_recognition(&mut self, ctx: &Context, can_start: bool) {
        self.pins
            .update_recognition(ctx, &mut self.recognition, can_start);
    }
}

/// A pin action is checked and dispatched once, regardless of which window sent it.
/// Hosts supply window observations, clipboard access and presentation.
pub(crate) trait PinHost: EditorHost {
    type Observation;

    fn close_pin_menu(&mut self, ctx: &Context);
    fn open_menu(&mut self, id: u64, at: Pos2, observed: Self::Observation, ctx: &Context);
    fn unlock_hint(&mut self, id: u64, ctx: &Context);
    fn dismiss_unlock_hint(&mut self, id: u64, ctx: &Context);
    fn release_pin(&mut self, id: u64, pin: PinWindow<Self::Window>, ctx: &Context);
    fn move_pin(&self, id: u64, steps: [i32; 2], observed: Self::Observation, ctx: &Context);
    fn zoom_pin(&mut self, id: u64, commands: &[Zoom], observed: Self::Observation, ctx: &Context);
    fn transfer_pin_image(&mut self, id: u64, cut: bool, ctx: &Context);
    fn copy_image_text(&mut self, id: u64, selection: Option<&ImageTextSelection>, ctx: &Context);
    fn request_paste(&mut self, id: u64, ctx: &Context);
    fn paste(&mut self, image: Option<Arc<ColorImage>>, ctx: &Context);

    fn dispatch_pin(
        &mut self,
        action: Action,
        observed: Self::Observation,
        capturing: bool,
        ctx: &Context,
    ) {
        if self.session().launcher.recording.blocks_input(ctx)
            || (capturing
                && !matches!(
                    action,
                    Action::ClosePin(_)
                        | Action::UnlockAll
                        | Action::TransferImage { cut: false, .. }
                ))
        {
            return;
        }
        let action = pin::editor_clipboard_action(ctx, &action).map_or(action, |editor| {
            self.close_pin_menu(ctx);
            editor
        });
        match action {
            Action::LocatePin(id) => self.select_pin(id, ctx),
            Action::RenamePin(id, name) => self.session().pins.rename(id, name),
            Action::Flip(id, horizontal) => {
                self.session().pins.flip(id, horizontal, ctx);
                self.close_pin_menu(ctx);
            }
            Action::EditPin(id) => {
                self.close_pin_menu(ctx);
                self.begin_editor(id, ctx);
            }
            Action::Editor(id, generation, command) => {
                self.editor_command(id, generation, command, ctx)
            }
            Action::UnlockHint(id) => self.unlock_hint(id, ctx),
            Action::UnlockAll => self.unlock_pins(ctx),
            Action::ClosePin(id) => self.close_pin(id, ctx),
            Action::ClosePins => self.close_pins(ctx),
            Action::ToggleLock(id) => self.toggle_pin_lock(id, ctx),
            Action::TransferImage { id, cut } => {
                self.transfer_pin_image(id, cut, ctx);
                if !cut {
                    self.close_pin_menu(ctx);
                }
            }
            Action::CopyImageText { id, selection } => {
                self.copy_image_text(id, selection.as_ref(), ctx)
            }
            Action::RetryImageText(id) => self.session().pins.retry_image_text(ctx, id),
            Action::RequestPaste(id) => self.request_paste(id, ctx),
            Action::Paste { image, .. } => self.paste(image, ctx),
            Action::MenuPin(id, at) => self.open_menu(id, at, observed, ctx),
            Action::Move(id, steps) => self.move_pin(id, steps, observed, ctx),
            Action::Zoom(id, commands) => self.zoom_pin(id, &commands, observed, ctx),
        }
    }

    fn close_pin(&mut self, id: u64, ctx: &Context) {
        if let Some(pin) = self.session().pins.take_unlocked(id) {
            self.finish_pin_close(id, pin, ctx);
        }
    }

    fn finish_pin_close(&mut self, id: u64, pin: PinWindow<Self::Window>, ctx: &Context) {
        if self.session().editing_pin() == Some(id) {
            self.end_editor(false, ctx);
        }
        self.release_pin(id, pin, ctx);
    }

    fn close_pins(&mut self, ctx: &Context) {
        self.close_pin_menu(ctx);
        for id in self.session().pins.ids_with_lock(false) {
            self.close_pin(id, ctx);
        }
    }

    fn unlock_pins(&mut self, ctx: &Context) {
        for id in self.session().pins.ids_with_lock(true) {
            self.set_pin_locked(id, false, ctx);
        }
    }

    fn toggle_pin_lock(&mut self, id: u64, ctx: &Context) {
        if let Some(locked) = self.session().pins.get(&id).map(PinWindow::locked) {
            self.set_pin_locked(id, !locked, ctx);
        }
    }

    fn set_pin_locked(&mut self, id: u64, locked: bool, ctx: &Context) {
        let session = self.session();
        if session
            .pins
            .get(&id)
            .is_none_or(|pin| pin.locked() == locked)
        {
            return;
        }
        // An editor already holds the resize constraint. Transfer it to the lock
        // without briefly making the window resizable.
        let editing = session.editing_pin() == Some(id);
        if !editing && let Err(error) = self.constrain_pin(id, locked, ctx) {
            self.session().message = Some(error);
            return;
        }
        self.session().pins[&id].content.set_locked(locked);
        if editing {
            self.end_editor(false, ctx);
        } else {
            pin::forget_input(ctx, id);
        }
        if !locked {
            self.dismiss_unlock_hint(id, ctx);
        }
        self.close_pin_menu(ctx);
        ctx.request_repaint_of(pin_id(id));
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}
