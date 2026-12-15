//! Editor lifecycle shared by native and virtual window hosts.
use super::{
    editor::Panels,
    session::AppSession,
    window::{EditEntry, pin_id},
};
use egui::{Context, ViewportCommand, ViewportId};
use snip2pin::{
    i18n::Message,
    pin::Zoom,
    ui::editor::{self, Command, CommandEffect},
};

pub(crate) enum EditExit {
    Apply,
    Cancel,
    CancelAndLock,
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
        if session.launcher.recording.blocks_input(ctx) {
            return;
        }
        match session.pins.edit_entry(ctx, id) {
            Some(EditEntry::Start) => {}
            Some(EditEntry::Focus) => {
                self.select_pin(id, ctx);
                return;
            }
            None => return,
        }
        self.end_editor(EditExit::Cancel, ctx);
        let session = self.session();
        let Some(generation) = session.pins.begin_edit(ctx, id) else {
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
        // Keep the editor's viewport and resize constraint until the final
        // crop (including a rollback) has been applied to the image window.
        if let Some(resize) = session
            .pins
            .finish_edit(ctx, id, matches!(exit, EditExit::Apply))
        {
            self.resize_editor_pin(id, resize, ctx);
        }
        if !matches!(exit, EditExit::CancelAndLock)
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
        let Some(panels) = session.editing.as_ref().filter(|panels| panels.id == id) else {
            return;
        };
        let toolbar = panels.viewport();
        let Some(effect) = session.pins.edit_command(ctx, id, generation, command) else {
            return;
        };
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
