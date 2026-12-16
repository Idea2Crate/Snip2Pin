//! Register the hovered egui control with the system. Native objects stay on
//! the UI thread, including when a secondary viewport stops being painted.
use egui::{Context, Rect, Response, ViewportId};
use snip2pin::{capture::DESKTOP_UNITS, ui::tooltip};
use std::{cell::RefCell, sync::Arc};

#[cfg_attr(target_os = "macos", path = "../macos/tooltip.rs")]
#[cfg_attr(target_os = "windows", path = "../windows/tooltip.rs")]
mod backend;

#[derive(PartialEq)]
struct Hint {
    owner: ViewportId,
    rect: Rect,
    scale: f32,
    width: f32,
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
                && let Some(tool) = hint.attach(ctx)
            {
                *slot = Some((hint, tool));
            }
        });
    }

    fn on_exit(&mut self, _: &Context) {
        ACTIVE.set(None);
    }
}

impl Hint {
    fn attach(&self, ctx: &Context) -> Option<backend::Tool> {
        // Deferred viewports have no raw handle. Resolve the window at the
        // event's screen point and verify its client coordinates in the backend.
        let (screen, local) = ctx.input(|i| {
            let point = i.pointer.hover_pos()?;
            Some((i.viewport().inner_rect?.min + point.to_vec2(), point))
        })?;
        backend::Tool::attach(self, screen * self.scale, local * self.scale)
    }
}

pub(crate) fn configure(ctx: &Context, _: impl FnOnce() -> Arc<[Rect]>) {
    if ctx.plugin_opt::<Tooltips>().is_none() {
        ctx.add_plugin(Tooltips::default());
        tooltip::install(ctx, Native);
    }
}

struct Native;

impl tooltip::Host for Native {
    fn dismiss(&self, ctx: &Context) -> bool {
        ctx.with_plugin::<Tooltips, _>(|tips| tips.0 = None);
        ACTIVE.take().is_some()
    }

    fn show(&self, response: &Response, text: String) {
        let ctx = &response.ctx;
        let scale = DESKTOP_UNITS.viewport_scale(ctx);
        let Some(rect) = egui::PopupAnchor::from(response).rect(response.id, ctx) else {
            return;
        };
        let hint = Hint {
            owner: ctx.viewport_id(),
            rect: rect * scale,
            scale,
            width: ctx.global_style().spacing.tooltip_width * scale,
            text,
        };
        ctx.with_plugin::<Tooltips, _>(|tips| {
            tips.0.get_or_insert(hint);
        });
    }
}
