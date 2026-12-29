//! Long-lived application state used by both window hosts.
use super::{
    editor::Panels,
    pins::{PinSession, PinWindow, pin_id},
};
use egui::{ColorImage, Context, Pos2, ViewportCommand, ViewportId};
use snip2pin::{
    editor::EditorPlacement,
    i18n::Message,
    pin::{ImageTextSelection, RecognitionWorker, Zoom},
    ui::{
        editor::{self, Command, CommandEffect},
        launcher,
        pin::{self, Action},
    },
};
use std::sync::Arc;

pub(crate) struct AppSession<W> {
    pub(crate) launcher: launcher::State,
    pub(crate) pins: PinSession<W>,
    editing: Option<Panels>,
    pub(crate) message: Option<Message>,
    recognition: RecognitionWorker,
    #[cfg(test)]
    pub(crate) ocr_jobs: Option<std::sync::mpsc::Sender<snip2pin::pin::RecognitionCompletion>>,
}

impl<W> AppSession<W> {
    pub(crate) fn new(launcher: launcher::State, message: Option<Message>) -> Self {
        Self {
            launcher,
            pins: PinSession::default(),
            editing: None,
            message,
            recognition: RecognitionWorker::default(),
            #[cfg(test)]
            ocr_jobs: None,
        }
    }

    pub(crate) fn editor(&self) -> Option<&Panels> {
        self.editing.as_ref()
    }

    pub(crate) fn editing_pin(&self) -> Option<u64> {
        self.editor().map(|panels| panels.id)
    }

    pub(crate) fn show_editor(
        &mut self,
        ctx: &Context,
        placement: impl FnOnce(&Panels, &PinWindow<W>) -> Option<EditorPlacement>,
        emit: impl Fn(Action, &Context) + Clone + Send + Sync + 'static,
    ) {
        let Some(panels) = self.editing.as_mut() else {
            return;
        };
        let Some(pin) = self.pins.get(&panels.id) else {
            return;
        };
        let placement = placement(panels, pin);
        let observed = ctx.input(|input| input.raw.viewports.get(&panels.viewport())?.inner_rect);
        panels.show(ctx, placement, observed, &mut self.message, emit);
    }

    pub(crate) fn update_recognition(&mut self, ctx: &Context, can_start: bool) {
        // App tests use a controlled queue and never launch background I/O.
        #[cfg(test)]
        let can_start = can_start && self.ocr_jobs.is_some();
        self.recognition.update(
            ctx,
            self.pins
                .iter()
                .rev()
                .map(|(&id, pin)| (id, pin.content.bitmap())),
            self.editing_pin(),
            can_start,
            |source, job| {
                #[cfg(test)]
                if let Some(jobs) = &self.ocr_jobs {
                    return jobs.send(job).map_err(std::io::Error::other);
                }
                crate::platform::ocr::start(source, job)
            },
        );
    }
}

pub(crate) enum EditExit {
    Apply,
    Cancel,
    Lock,
    Close,
}

pub(crate) trait EditorHost {
    type Window;

    fn session(&mut self) -> &mut AppSession<Self::Window>;
    fn editor_blocked(&self) -> bool;
    fn select_pin(&mut self, id: u64, ctx: &Context);
    fn resize_editor_pin(&mut self, id: u64, resize: Zoom, ctx: &Context);

    /// Apply the same native constraints for an editor or a locked pin.
    fn constrain_pin(&mut self, _id: u64, _locked: bool, _ctx: &Context) -> Result<(), Message> {
        Ok(())
    }

    fn begin_editor(&mut self, id: u64, ctx: &Context) {
        if self.editor_blocked() {
            return;
        }
        let session = self.session();
        if session.launcher.recording.blocks_input(ctx)
            || session.pins.get(&id).is_none_or(PinWindow::locked)
        {
            return;
        }
        if session.editing_pin() == Some(id) {
            self.select_pin(id, ctx);
            return;
        }

        self.end_editor(EditExit::Cancel, ctx);
        let session = self.session();
        let Some(pin) = session.pins.get_mut(&id) else {
            return;
        };
        let Some(generation) = editor::begin(ctx, id, &mut pin.content) else {
            return;
        };
        session.editing = Some(Panels::new(id, generation));
        if let Err(error) = self.constrain_pin(id, true, ctx) {
            self.end_editor(EditExit::Cancel, ctx);
            self.session().message = Some(error);
            return;
        }
        self.select_pin(id, ctx);
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    fn end_editor(&mut self, exit: EditExit, ctx: &Context) {
        let session = self.session();
        let Some(id) = session.editing_pin() else {
            return;
        };
        editor::set_toolbar_space_hint(&mut session.message, false);
        let resize = session.pins.get_mut(&id).and_then(|pin| {
            editor::finish(ctx, id, &mut pin.content, matches!(exit, EditExit::Apply))
        });

        // Apply a crop or rollback while the editor still owns the constraint.
        // Closing skips geometry changes. Locking keeps the constraint.
        if let Some(resize) = resize
            && !matches!(exit, EditExit::Close)
        {
            self.resize_editor_pin(id, resize, ctx);
        }
        if matches!(exit, EditExit::Apply | EditExit::Cancel)
            && let Err(error) = self.constrain_pin(id, false, ctx)
        {
            self.session().message = Some(error);
        }
        if let Some(panels) = self.session().editing.take() {
            panels.close(ctx);
        }
    }

    fn editor_command(&mut self, id: u64, generation: u64, command: Command, ctx: &Context) {
        let session = self.session();
        let Some(panels) = session.editor().filter(|panels| panels.id == id) else {
            return;
        };
        let Some(pin) = session.pins.get(&id) else {
            return;
        };
        let Some(effect) = editor::handle_command(ctx, id, &pin.content, generation, command)
        else {
            return;
        };
        let toolbar = panels.viewport();
        ctx.request_repaint_of(ViewportId::ROOT);
        match effect {
            CommandEffect::Finish { apply } => {
                let exit = if apply {
                    EditExit::Apply
                } else {
                    EditExit::Cancel
                };
                self.end_editor(exit, ctx);
                return;
            }
            CommandEffect::ResizeForCrop(resize) => self.resize_editor_pin(id, resize, ctx),
            CommandEffect::MoveToolbar(position) => {
                ctx.send_viewport_cmd_to(toolbar, ViewportCommand::OuterPosition(position));
            }
            CommandEffect::Repaint => {}
        }
        ctx.request_repaint_of(toolbar);
        ctx.request_repaint_of(pin_id(id));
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
    /// Report whether the clipboard accepted the image. Only a successful cut closes it.
    fn transfer_pin_image(&mut self, id: u64, cut: bool, ctx: &Context) -> bool;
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
            Action::ClosePin(id) | Action::Escape(id) => self.close_pin(id, ctx),
            Action::ClosePins => self.close_pins(ctx),
            Action::ToggleLock(id) => self.toggle_pin_lock(id, ctx),
            Action::TransferImage { id, cut } => {
                if self.transfer_pin_image(id, cut, ctx) && cut {
                    self.close_pin(id, ctx);
                } else if !cut {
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
        if self.session().editing_pin() == Some(id) {
            self.end_editor(EditExit::Close, ctx);
        }
        if let Some(pin) = self.session().pins.take_unlocked(id) {
            self.release_pin(id, pin, ctx);
        }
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
        if session.editing_pin() == Some(id) {
            self.end_editor(EditExit::Lock, ctx);
        } else if let Err(error) = self.constrain_pin(id, locked, ctx) {
            self.session().message = Some(error);
            return;
        } else {
            pin::forget_input(ctx, id);
        }
        if let Some(pin) = self.session().pins.get(&id) {
            pin.content.set_locked(locked);
        }
        if !locked {
            self.dismiss_unlock_hint(id, ctx);
        }
        self.close_pin_menu(ctx);
        ctx.request_repaint_of(pin_id(id));
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}
