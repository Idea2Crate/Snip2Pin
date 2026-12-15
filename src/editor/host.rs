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
        self.end_editor(false, ctx);
        let session = self.session();
        let Some(generation) = session.pins.begin_edit(ctx, id) else {
            return;
        };
        session.editing = Some(Panels::new(id, generation));
        if let Err(error) = self.constrain_pin(id, true, ctx) {
            self.end_editor(false, ctx);
            self.session().message = Some(error);
            return;
        }
        self.select_pin(id, ctx);
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    fn end_editor(&mut self, apply: bool, ctx: &Context) {
        let session = self.session();
        let Some(panels) = session.editing.take() else {
            return;
        };
        editor::set_toolbar_space_hint(&mut session.message, false);
        if session
            .pins
            .get(&panels.id)
            .is_some_and(|pin| !pin.locked())
            && let Err(error) = self.constrain_pin(panels.id, false, ctx)
        {
            self.session().message = Some(error);
        }
        if let Some(resize) = self.session().pins.finish_edit(ctx, panels.id, apply) {
            // The host may need the panel's observations for the final crop.
            self.resize_editor_pin(panels.id, resize, ctx);
        }
        panels.close(ctx);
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
                self.end_editor(apply, ctx);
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
