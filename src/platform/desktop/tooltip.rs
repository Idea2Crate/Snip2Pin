//! Register the hovered egui control with the system. Native objects stay on
//! the UI thread, including when a secondary viewport stops being painted.
use egui::{Context, Rect, Response, ViewportId};
use std::cell::RefCell;

#[cfg_attr(target_os = "macos", path = "../macos/tooltip.rs")]
#[cfg_attr(target_os = "windows", path = "../windows/tooltip.rs")]
mod backend;

#[derive(PartialEq)]
struct Hint {
    owner: ViewportId,
    rect: Rect,
    text: String,
}

thread_local! {
    static ACTIVE: RefCell<Option<(Hint, backend::Tool)>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Tooltips(Option<Hint>);

impl egui::Plugin for Tooltips {
    fn debug_name(&self) -> &'static str {
        "Native tooltips"
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        let owner = ctx.viewport_id();
        let pending = self.0.take_if(|hint| hint.owner == owner);
        ACTIVE.with_borrow_mut(|slot| {
            if let Some((last, _)) = slot {
                if let Some(next) = &pending {
                    if last == next {
                        return;
                    }
                } else if last.owner != owner
                    && ctx.input(|i| i.raw.viewports.contains_key(&last.owner))
                {
                    return;
                }
            }
            *slot = None;
            if let Some(hint) = pending
                && let Some(tool) = backend::Tool::attach(ctx, hint.rect, &hint.text)
            {
                *slot = Some((hint, tool));
            }
        });
    }

    fn on_exit(&mut self, _: &Context) {
        ACTIVE.set(None);
    }
}

pub fn install(ctx: &Context) {
    ctx.add_plugin(Tooltips::default());
}

pub(crate) fn dismiss(ctx: &Context) -> bool {
    ctx.with_plugin::<Tooltips, _>(|tips| tips.0 = None);
    ACTIVE.take().is_some()
}

pub(crate) fn installed(ctx: &Context) -> bool {
    ctx.plugin_opt::<Tooltips>().is_some()
}

pub(crate) fn register(response: &Response, text: impl FnOnce() -> String) {
    let ctx = &response.ctx;
    ctx.with_plugin::<Tooltips, _>(|tips| {
        tips.0 = Some(Hint {
            owner: ctx.viewport_id(),
            rect: ctx
                .layer_transform_to_global(response.layer_id)
                .unwrap_or_default()
                * response.interact_rect,
            text: text(),
        });
    });
}
