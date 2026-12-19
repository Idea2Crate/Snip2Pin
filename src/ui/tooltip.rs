//! One control-level API. The host chooses where egui's hint can be displayed.
use egui::{Context, Event, Pos2, Response};

type Show = fn(&Response, String);

/// A host can paint inside egui or attach a native tooltip to the control.
struct Host {
    show: Show,
    dismiss: fn(&Context) -> bool,
    state: State,
    pointer: Option<Pos2>,
}

enum State {
    Ready,
    Capturing,
    WaitingForMovement,
}

impl egui::Plugin for Host {
    fn debug_name(&self) -> &'static str {
        "Hover hints"
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        // Uncovering a window can replay the same point after PointerGone.
        // The capture overlay and the control have different local origins.
        let point = ui.input(|i| {
            i.events.iter().rev().find_map(|event| match event {
                Event::PointerMoved(pos) | Event::PointerButton { pos, .. } => {
                    let origin = i.viewport().inner_rect.map_or(Pos2::ZERO, |r| r.min);
                    Some(((origin + pos.to_vec2()) * i.pixels_per_point()).round())
                }
                _ => None,
            })
        });
        if let Some(point) = point
            && self.pointer.replace(point) != Some(point)
            && matches!(self.state, State::WaitingForMovement)
        {
            self.state = State::Ready;
        }
    }
}

pub fn install(ctx: &Context, show: Show, dismiss: fn(&Context) -> bool) {
    // A display refresh can reconfigure the host during capture.
    if let Some(host) = ctx.plugin_opt::<Host>() {
        let mut host = host.lock();
        host.show = show;
        host.dismiss = dismiss;
        return;
    }
    ctx.add_plugin(Host {
        show,
        dismiss,
        state: State::Ready,
        pointer: None,
    });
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

/// This also runs on shortcuts while the owning window is not painting.
pub fn begin_capture(ctx: &Context) -> bool {
    ctx.with_plugin(|host: &mut Host| {
        host.state = State::Capturing;
        host.dismiss
    })
    .is_some_and(|dismiss| dismiss(ctx))
}

/// A capture or focus change can leave a stale hover at the last pointer position.
pub fn resume_on_move(ctx: &Context) {
    ctx.with_plugin(|host: &mut Host| host.state = State::WaitingForMovement);
}

fn renderer(ctx: &Context) -> Option<Show> {
    ctx.with_plugin(|host: &mut Host| matches!(host.state, State::Ready).then_some(host.show))
        .unwrap_or(Some(inline))
}

pub fn suppressed(ctx: &Context) -> bool {
    renderer(ctx).is_none()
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
            && ctx.input(|i| !i.pointer.any_down() && i.viewport().visible() != Some(false))
            && let Some(show) = renderer(ctx)
        {
            show(response, text.into());
        }
        self
    }
}
