//! AppKit integrations live as long as their owning application or pin.
use super::*;
use std::cell::Cell;

mod dock;
pub(crate) use platform::macos_drag::PressId;

#[derive(Default)]
pub(crate) struct Services {
    _display_observer: Option<platform::macos_displays::DisplayChanges>,
    pub(crate) pin_drag: platform::macos_drag::DragEvents,
    dock: Option<dock::Dock>,
}

impl Services {
    pub(crate) fn install(
        ctx: &egui::Context,
        sender: &Sender<Event>,
        display_generation: &Arc<AtomicU64>,
        message: &mut Option<Message>,
    ) -> Self {
        let mut report = |error| *message = Some(error);
        let mut dock = dock::Dock::new(menu_callback(ctx, sender))
            .map_err(&mut report)
            .ok();
        if let Some(dock) = &mut dock
            && let Err(error) = dock.load_menu()
        {
            report(error);
        }
        let pin_drag = platform::macos_drag::DragEvents::install()
            .map_err(&mut report)
            .unwrap_or_default();

        let generation = display_generation.clone();
        let sender = sender.clone();
        let ctx = ctx.clone();
        let display_observer = platform::macos_displays::DisplayChanges::install(move || {
            generation.fetch_add(1, Ordering::AcqRel);
            let _ = sender.send(Event::DisplaysChanged);
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_of(ViewportId::ROOT);
        })
        .map_err(report)
        .ok();
        Self {
            dock,
            pin_drag,
            _display_observer: display_observer,
        }
    }

    pub(crate) fn update_menu(&mut self, state: crate::tray::MenuState) {
        if let Some(dock) = &mut self.dock {
            dock.update(state);
        }
    }

    pub(crate) fn resolve_quit(&self, approved: bool) {
        if let Some(dock) = &self.dock {
            dock.resolve_quit(approved);
        }
    }

    pub(crate) fn begin_drag(&self, id: u64, press: PressId) {
        self.pin_drag.begin(id, press);
    }

    pub(crate) fn commands(&self, id: u64, isolated: bool) -> Commands {
        Commands {
            id,
            drag: (!isolated).then(|| self.pin_drag.requests()),
        }
    }
}

pub(crate) struct Commands {
    id: u64,
    drag: Option<platform::macos_drag::DragRequests>,
}

impl Commands {
    pub(crate) fn send(&self, ctx: &egui::Context, command: ViewportCommand) -> Option<PressId> {
        // AppKit owns resizing and needs the original press to start a drag.
        if matches!(command, ViewportCommand::BeginResize(_)) {
            return None;
        }
        if command == ViewportCommand::StartDrag
            && let Some(requests) = &self.drag
        {
            if ctx.current_pass_index() == 0
                && let Some(origin) = ctx.input(|input| input.pointer.press_origin())
            {
                return requests.matching(self.id, origin, ctx.pixels_per_point());
            }
            return None;
        }
        ctx.send_viewport_cmd(command);
        None
    }
}

#[derive(Default)]
pub(crate) struct PinPresentation {
    lock_limits: Option<platform::PinLock>,
    show_requested: Cell<bool>,
}

impl PinPresentation {
    pub(crate) fn set_locked(
        &mut self,
        _: &egui::Context,
        id: u64,
        locked: bool,
        isolated: bool,
    ) -> Result<(), Message> {
        if !isolated && self.lock_limits.is_some() != locked {
            platform::set_pin_locked(id, locked, &mut self.lock_limits)?;
        }
        Ok(())
    }

    pub(crate) fn builder(
        &self,
        ctx: &egui::Context,
        id: u64,
        initial: egui::Rect,
        _: bool,
    ) -> egui::ViewportBuilder {
        // Querying maximized state moves an ordered borderless AppKit window.
        // Native geometry confirms hidden backend initialization, even when
        // occlusion prevents the image callback from painting its first frame.
        let initialized = ctx.input(|input| {
            input
                .raw
                .viewports
                .get(&pin_id(id))
                .is_some_and(|viewport| viewport.inner_rect.is_some())
        });
        if initialized && !self.show_requested.replace(true) {
            ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::Visible(true));
        }
        pin_builder(platform::pin_window::title(id), initial, true).with_visible(false)
    }
}
