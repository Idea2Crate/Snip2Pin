//! Open pins, per-window input and clipboard state for one application.
use std::{
    collections::{BTreeMap, btree_map::Entry},
    ops::Deref,
    sync::Arc,
};

use egui::{ColorImage, Context, Rect, ViewportBuilder, ViewportId};
use snip2pin::{
    i18n::Message,
    pin::{CaptureCrop, ImageTextSelection, PinBitmap, PinClipboard, PinContent, PreparedPaste},
    ui::{editor, launcher, launcher::PinEntry, pin as pin_view},
};

pub(crate) fn pin_id(id: u64) -> ViewportId {
    ViewportId::from_hash_of(("pin", id))
}

pub(crate) fn pin_builder(title: String, initial: Rect, resizable: bool) -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(title)
        .with_decorations(false)
        .with_transparent(false)
        .with_has_shadow(true)
        .with_position(initial.min)
        .with_inner_size(initial.size())
        .with_resizable(resizable)
        .with_always_on_top()
        .with_active(false)
        .with_taskbar(false)
}

/// The same pin owns its content and the window state supplied by its host.
pub(crate) struct PinWindow<W> {
    pub(crate) content: PinContent,
    pub(crate) window: W,
}

impl<W> PinWindow<W> {
    pub(crate) fn new(content: PinContent, window: W) -> Self {
        Self { content, window }
    }

    pub(crate) fn locked(&self) -> bool {
        self.content.locked()
    }

    /// A shared bitmap can outlive its pin. Check both weak handles on each deferred frame.
    pub(crate) fn frame_reader(
        &self,
        ctx: &Context,
        id: u64,
    ) -> impl Fn(&egui::Ui, f32) -> Option<PinFrame> + use<W> {
        if pin_view::publish_image_text(ctx, id, self.content.bitmap()) {
            ctx.request_repaint_of(pin_id(id));
        }
        let bitmap = Arc::downgrade(self.content.bitmap());
        let locked = self.content.lock_reader();
        let orientation = self.content.orientation;
        move |ui, scale| {
            let locked = locked()?;
            let bitmap = bitmap.upgrade()?;
            let (focused, origin) = ui.input(|input| {
                let viewport = input.viewport();
                (
                    viewport.focused == Some(true),
                    viewport.inner_rect.map(|rect| rect.min),
                )
            });
            Some(PinFrame {
                id,
                bitmap,
                interaction: pin_view::Interaction {
                    locked,
                    orientation,
                    focused,
                    space: pin_view::InputSpace { origin, scale },
                },
            })
        }
    }
}

pub(crate) struct PinFrame {
    id: u64,
    bitmap: Arc<PinBitmap>,
    pub(crate) interaction: pin_view::Interaction,
}

impl PinFrame {
    pub(crate) fn show(
        self,
        ui: &mut egui::Ui,
        dispatch: &dyn Fn(pin_view::Action),
        command: impl FnMut(egui::ViewportCommand),
    ) {
        let id = self.id;
        if !ui.is_enabled() {
            pin_view::forget_input(ui.ctx(), id);
        }
        if editor::active(ui.ctx(), id) {
            super::editor::observe_viewport(ui, pin_id(id));
            if ui.is_enabled() && self.interaction.focused {
                super::editor::route_toolbar_focus(ui, id);
            }
        }
        let target = self
            .interaction
            .focused
            .then_some((id, self.interaction.locked));
        pin_view::route_gesture(ui, dispatch);
        pin_view::show(
            ui,
            id,
            &self.bitmap.texture,
            self.interaction,
            dispatch,
            command,
        );
        pin_view::route_clipboard(ui, target, Some(id), dispatch);
    }
}

const CLIPBOARD_TEXT_CHANGED: &str = "pin-clipboard-text-changed";

// TextEdit can replace the clipboard from any viewport. The last copy wins.
pub(super) fn track_clipboard(ctx: &Context) {
    ctx.on_end_pass(
        "pin clipboard",
        Arc::new(|ctx| {
            let text_copied = ctx.output(|output| {
                output
                    .commands
                    .iter()
                    .rev()
                    .find_map(|command| match command {
                        egui::OutputCommand::CopyText(_) => Some(true),
                        egui::OutputCommand::CopyImage(_) => Some(false),
                        _ => None,
                    })
            });
            if let Some(text_copied) = text_copied {
                ctx.data_mut(|data| {
                    data.insert_temp(egui::Id::unique(CLIPBOARD_TEXT_CHANGED), text_copied);
                });
                if text_copied {
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
            }
        }),
    );
}

/// Open pins and clipboard metadata for one application session.
pub(crate) struct PinSession<W> {
    pins: BTreeMap<u64, PinWindow<W>>,
    last_id: u64,
    clipboard: PinClipboard,
}

impl<W> Default for PinSession<W> {
    fn default() -> Self {
        Self {
            pins: BTreeMap::new(),
            last_id: 0,
            clipboard: PinClipboard::default(),
        }
    }
}

impl<W> Deref for PinSession<W> {
    type Target = BTreeMap<u64, PinWindow<W>>;

    fn deref(&self) -> &Self::Target {
        &self.pins
    }
}

impl<W> PinSession<W> {
    pub(crate) fn sync_clipboard(&mut self, ctx: &Context) {
        if ctx.data_mut(|data| {
            data.remove_temp::<bool>(egui::Id::unique(CLIPBOARD_TEXT_CHANGED))
                .unwrap_or(false)
        }) {
            self.clipboard.clear();
        }
    }

    pub(crate) fn entries(
        &self,
        focused: Option<u64>,
        visible: impl Fn(&PinWindow<W>) -> bool,
    ) -> Vec<PinEntry<'_>> {
        self.pins
            .iter()
            .rev()
            .filter(|(_, pin)| visible(pin))
            .map(|(&id, pin)| PinEntry::new(id, &pin.content, focused == Some(id)))
            .collect()
    }

    pub(crate) fn forget_input(&self, ctx: &Context) {
        launcher::cancel_pin_list_drag(ctx);
        for &id in self.pins.keys() {
            pin_view::forget_input(ctx, id);
        }
    }

    pub(crate) fn retry_image_text(&self, ctx: &Context, id: u64) {
        if let Some(pin) = self.pins.get(&id) {
            pin_view::retry_image_text(ctx, id, pin.content.bitmap());
        }
    }

    pub(crate) fn get_mut(&mut self, id: &u64) -> Option<&mut PinWindow<W>> {
        self.pins.get_mut(id)
    }

    fn insert(&mut self, id: u64, pin: PinWindow<W>) {
        self.last_id = id;
        self.pins.insert(id, pin);
    }

    pub(crate) fn create(&mut self, make: impl FnOnce(u64) -> PinWindow<W>) -> u64 {
        let id = self.last_id + 1;
        self.insert(id, make(id));
        id
    }

    pub(crate) fn add_capture(
        &mut self,
        ctx: &Context,
        crop: CaptureCrop,
        work_area: Rect,
        ratio: f32,
        make_window: impl FnOnce(u64, Rect) -> W,
    ) -> u64 {
        self.create(|id| {
            let (content, initial) = crop.into_pin(ctx, id, work_area, ratio);
            PinWindow::new(content, make_window(id, initial))
        })
    }

    /// Check the current lock when the close request is consumed.
    pub(crate) fn take_unlocked(&mut self, id: u64) -> Option<PinWindow<W>> {
        match self.pins.entry(id) {
            Entry::Occupied(pin) if !pin.get().locked() => Some(pin.remove()),
            _ => None,
        }
    }

    pub(crate) fn transform_target(&self, id: u64) -> Option<&PinWindow<W>> {
        self.pins.get(&id).filter(|pin| pin.content.can_transform())
    }

    pub(crate) fn ids_with_lock(&self, locked: bool) -> Vec<u64> {
        self.pins
            .iter()
            .filter_map(|(&id, pin)| (pin.locked() == locked).then_some(id))
            .collect()
    }

    pub(crate) fn rename(&mut self, id: u64, name: String) {
        if let Some(pin) = self.pins.get_mut(&id) {
            pin.content.name = name;
        }
    }

    pub(crate) fn flip(&mut self, id: u64, horizontal: bool, ctx: &Context) {
        if self
            .pins
            .get_mut(&id)
            .is_some_and(|pin| pin.content.try_flip(horizontal))
        {
            ctx.request_repaint_of(pin_id(id));
        }
    }

    pub(crate) fn transfer_image<E>(
        &mut self,
        id: u64,
        bounds: impl FnOnce(&PinWindow<W>) -> Option<Rect>,
        cut: bool,
        write: impl FnOnce(Arc<ColorImage>) -> Result<(), E>,
    ) -> Result<bool, E> {
        let Some(pin) = self.pins.get(&id) else {
            return Ok(false);
        };
        self.clipboard.copy(bounds(pin), cut, &pin.content, write)
    }

    pub(crate) fn copy_text<E>(
        &mut self,
        ctx: &Context,
        id: u64,
        selection: Option<&ImageTextSelection>,
        write: impl FnOnce(String) -> Result<(), E>,
    ) -> Result<bool, E> {
        let Some(pin) = self.pins.get(&id) else {
            return Ok(false);
        };
        pin_view::copy_image_text(
            ctx,
            id,
            pin.content.bitmap(),
            selection,
            &mut self.clipboard,
            write,
        )
    }

    /// Allocate an ID only after placement succeeds. The clipboard is observed
    /// first so a new image invalidates the previous snapshot even on failure.
    pub(crate) fn paste(
        &mut self,
        pixels: Result<Arc<ColorImage>, Message>,
        max_edge: usize,
        place: impl FnOnce(u64, PreparedPaste<'_>) -> Result<PinWindow<W>, Message>,
    ) -> Result<u64, Message> {
        let id = self.last_id + 1;
        let image = self.clipboard.prepare_paste(pixels, max_edge)?;
        let pin = place(id, image)?;
        self.insert(id, pin);
        Ok(id)
    }
}

impl<'a, W> IntoIterator for &'a mut PinSession<W> {
    type Item = (&'a u64, &'a mut PinWindow<W>);
    type IntoIter = std::collections::btree_map::IterMut<'a, u64, PinWindow<W>>;

    fn into_iter(self) -> Self::IntoIter {
        self.pins.iter_mut()
    }
}

impl<W> IntoIterator for PinSession<W> {
    type Item = (u64, PinWindow<W>);
    type IntoIter = std::collections::btree_map::IntoIter<u64, PinWindow<W>>;

    fn into_iter(self) -> Self::IntoIter {
        self.pins.into_iter()
    }
}
