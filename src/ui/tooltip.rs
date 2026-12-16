//! One control-level API. The host chooses where egui's hint can be displayed.
use egui::{Context, Id, Response, ViewportId};
use std::sync::Arc;

/// A host may present hints outside the owning viewport.
pub trait Host: Send + Sync + 'static {
    fn show(&self, response: &Response, text: String);

    /// Return true if the system needs to process a dismissal before readback.
    fn dismiss(&self, _ctx: &Context) -> bool {
        false
    }
}

pub fn install(ctx: &Context, host: impl Host) {
    ctx.data_mut(|d| d.insert_temp::<Arc<dyn Host>>(Id::NULL, Arc::new(host)));
}

fn host(ctx: &Context) -> Option<Arc<dyn Host>> {
    ctx.data(|d| d.get_temp(Id::NULL))
}

/// Embedded surfaces and compositors without global window origins.
pub fn inline(response: &Response, text: String) {
    response.clone().on_hover_ui_at_pointer(|ui| {
        let margin = egui::Frame::popup(ui.style()).total_margin().sum().x;
        let width = (ui.ctx().content_rect().width() - margin).max(1.0);
        ui.set_max_width(width.min(ui.spacing().tooltip_width));
        ui.add(egui::Label::new(text).wrap());
    });
}

#[derive(Clone, Copy)]
enum Suppression {
    Capturing,
    UntilMovement(f64),
}

/// This also runs on shortcuts while the owning window is not painting.
pub fn begin_capture(ctx: &Context) -> bool {
    ctx.data_mut(|d| d.insert_temp(Id::NULL, Suppression::Capturing));
    host(ctx).is_some_and(|host| host.dismiss(ctx))
}

pub fn end_capture(ctx: &Context) {
    let now = ctx.input(|input| input.time);
    ctx.data_mut(|d| d.insert_temp(Id::NULL, Suppression::UntilMovement(now)));
}

pub fn suppressed(ctx: &Context, owner: ViewportId) -> bool {
    match ctx.data(|d| d.get_temp::<Suppression>(Id::NULL)) {
        Some(Suppression::Capturing) => true,
        Some(Suppression::UntilMovement(end)) => ctx.input_for(owner, |i| {
            // Each viewport retains its own last pointer event.
            i.pointer.time_since_last_movement() >= (i.time - end) as f32
        }),
        None => false,
    }
}

pub(crate) trait HoverHint {
    fn hint(self, text: impl Into<String>) -> Self;
    fn hint_with(&self, text: impl FnOnce() -> String);
}

impl HoverHint for Response {
    fn hint(self, text: impl Into<String>) -> Self {
        self.hint_with(|| text.into());
        self
    }

    fn hint_with(&self, text: impl FnOnce() -> String) {
        let ctx = &self.ctx;
        if !self.hovered()
            || !self.enabled()
            || suppressed(ctx, ctx.viewport_id())
            || ctx.input(|i| i.pointer.any_down() || i.viewport().visible() == Some(false))
        {
            return;
        }
        match host(ctx) {
            Some(host) => host.show(self, text()),
            None => inline(self, text()),
        }
    }
}
