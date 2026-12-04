//! The current pin menu and the viewport that owns its dismissal input.
use eframe::egui;

#[derive(Clone, Copy)]
pub struct MenuTarget {
    pub id: u64,
    pub anchor: Option<egui::Pos2>,
    pub generation: u64,
    pub(super) more_actions: bool,
}

#[derive(Clone, Copy, Default)]
pub struct MenuInput {
    target: Option<MenuTarget>,
    consumed: Option<(egui::ViewportId, u64)>,
    generation: u64,
}

impl MenuInput {
    fn key() -> egui::Id {
        egui::Id::unique("pin-menu-input")
    }

    /// Publish changes immediately so previously created deferred callbacks see
    /// them too. Dismissal owns its input viewport's frame, including UI re-passes.
    /// A hidden root need not paint before a pin can receive fresh input again.
    pub fn open(ctx: &egui::Context, id: u64, anchor: Option<egui::Pos2>) {
        super::forget_input(ctx, id);
        ctx.data_mut(|data| {
            let mut state = data.get_temp::<Self>(Self::key()).unwrap_or_default();
            if state.target.is_none() {
                state.consumed = None;
            }
            state.generation = state.generation.wrapping_add(1);
            state.target = Some(MenuTarget {
                id,
                anchor,
                generation: state.generation,
                more_actions: false,
            });
            data.insert_temp(Self::key(), state);
        });
    }

    pub fn close(ctx: &egui::Context) {
        Self::dismiss(ctx, None);
    }

    pub(super) fn close_for_pin(ctx: &egui::Context, id: u64) -> bool {
        Self::dismiss(ctx, Some(id))
    }

    fn dismiss(ctx: &egui::Context, pin: Option<u64>) -> bool {
        let stamp = (ctx.viewport_id(), ctx.cumulative_frame_nr());
        ctx.data_mut(|data| {
            let Some(mut state) = data.get_temp::<Self>(Self::key()) else {
                return false;
            };
            if state
                .target
                .is_none_or(|target| pin.is_some_and(|id| target.id != id))
            {
                return false;
            }
            state.target = None;
            state.consumed.get_or_insert(stamp);
            data.insert_temp(Self::key(), state);
            true
        })
    }

    /// Retain the actual input owner before a deferred root action closes the menu.
    pub fn consume(ctx: &egui::Context, generation: u64) -> bool {
        let stamp = (ctx.viewport_id(), ctx.cumulative_frame_nr());
        ctx.data_mut(|data| {
            let Some(mut state) = data.get_temp::<Self>(Self::key()) else {
                return false;
            };
            if state
                .target
                .is_none_or(|target| target.generation != generation)
            {
                return false;
            }
            state.consumed = Some(stamp);
            data.insert_temp(Self::key(), state);
            true
        })
    }

    pub fn current(ctx: &egui::Context) -> Option<MenuTarget> {
        ctx.data(|data| data.get_temp::<Self>(Self::key()))
            .and_then(|state| state.target)
    }

    pub(super) fn set_more_actions(ctx: &egui::Context, id: u64, more: bool) {
        ctx.data_mut(|data| {
            let Some(mut state) = data.get_temp::<Self>(Self::key()) else {
                return;
            };
            if let Some(target) = &mut state.target
                && target.id == id
            {
                target.more_actions = more;
                data.insert_temp(Self::key(), state);
            }
        });
    }

    pub fn blocks_input(ctx: &egui::Context) -> bool {
        let stamp = (ctx.viewport_id(), ctx.cumulative_frame_nr());
        ctx.data(|data| data.get_temp::<Self>(Self::key()))
            .is_some_and(|state| state.target.is_some() || state.consumed == Some(stamp))
    }
}
