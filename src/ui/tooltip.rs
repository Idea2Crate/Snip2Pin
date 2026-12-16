//! One control-level API. The host chooses where egui's hint can be displayed.
use egui::{Context, Id, Response, ViewportId};

/// A host can paint inside egui or attach a native tooltip to the control.
#[derive(Clone, Copy)]
struct Host {
    show: fn(&Response, String),
    dismiss: fn(&Context) -> bool,
}

pub fn install(ctx: &Context, show: fn(&Response, String), dismiss: fn(&Context) -> bool) {
    ctx.data_mut(|d| d.insert_temp(Id::NULL, Host { show, dismiss }));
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
    let host = ctx.data_mut(|d| {
        d.insert_temp(Id::NULL, Suppression::Capturing);
        d.get_temp::<Host>(Id::NULL)
    });
    host.is_some_and(|host| (host.dismiss)(ctx))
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
}

impl<T: std::borrow::Borrow<Response>> HoverHint for T {
    fn hint(self, text: impl Into<String>) -> Self {
        let response = self.borrow();
        let ctx = &response.ctx;
        if response.hovered()
            && response.enabled()
            && !suppressed(ctx, ctx.viewport_id())
            && ctx.input(|i| !i.pointer.any_down() && i.viewport().visible() != Some(false))
        {
            let host = ctx.data(|d| d.get_temp::<Host>(Id::NULL));
            let show: fn(&Response, String) = host.map_or(inline, |h| h.show);
            show(response, text.into());
        }
        self
    }
}
