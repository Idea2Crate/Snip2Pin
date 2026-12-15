//! Desktops where the window manager handles pin dragging and resizing.
use super::*;

#[derive(Default)]
pub(crate) struct Services {}

pub(crate) struct PressId;

impl Services {
    pub(crate) fn install(
        _: &egui::Context,
        _: &Sender<Event>,
        _: &Arc<AtomicU64>,
        _: &mut Option<Message>,
    ) -> Self {
        Self::default()
    }

    pub(crate) fn update_menu(&mut self, _: crate::tray::MenuState) {}

    pub(crate) fn resolve_quit(&self, _: bool) {}

    pub(crate) fn edit(&mut self, _: u64, _: bool, _: bool, _: bool) -> Result<(), Message> {
        Ok(())
    }

    pub(crate) fn begin_drag(&self, _: u64, _: PressId) {}

    pub(crate) fn commands(&self, _: u64, _: bool) -> Commands {
        Commands
    }
}

pub(crate) struct Commands;

impl Commands {
    pub(crate) fn send(&self, ctx: &egui::Context, command: ViewportCommand) -> Option<PressId> {
        ctx.send_viewport_cmd(command);
        None
    }
}

#[derive(Default)]
pub(crate) struct PinPresentation {}

impl PinPresentation {
    pub(crate) fn set_locked(
        &mut self,
        ctx: &egui::Context,
        id: u64,
        locked: bool,
        _: bool,
    ) -> Result<(), Message> {
        ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::Resizable(!locked));
        Ok(())
    }

    pub(crate) fn builder(
        &self,
        _: &egui::Context,
        id: u64,
        initial: egui::Rect,
        resizable: bool,
    ) -> egui::ViewportBuilder {
        let builder = pin_builder(platform::pin_window::title(id), initial, resizable);
        #[cfg(target_os = "windows")]
        let builder = builder.with_maximize_button(false);
        builder
    }
}
