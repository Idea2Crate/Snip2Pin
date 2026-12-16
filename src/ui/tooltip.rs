//! Shared pointer hints for native windows and the virtual desktop.
use egui::{
    Context, Frame, Id, Rect, Response, TextStyle, Tooltip, ViewportBuilder, ViewportCommand,
    ViewportId, emath::RectAlign,
};

use crate::platform::tooltip as host;
pub use host::{WorkAreas, install};

pub const WINDOW_TITLE: &str = "Snip2Pin · Tooltip";

fn hint_id(owner: ViewportId) -> ViewportId {
    ViewportId::from_hash_of(("pointer-tooltip", owner))
}

#[derive(Clone, Copy)]
enum Suppression {
    Capturing,
    UntilMovement(f64),
}

fn suppression_key() -> Id {
    Id::unique("tooltip-suppression")
}

/// Hide even the hints whose owner currently runs logic without painting.
/// A true result means the host needs to apply window commands before readback.
pub fn begin_capture(ctx: &Context) -> bool {
    ctx.data_mut(|d| d.insert_temp(suppression_key(), Suppression::Capturing));
    if host::installed(ctx) {
        return host::dismiss(ctx);
    }
    let owners = ctx.input(|i| {
        let windows = &i.raw.viewports;
        windows
            .keys()
            .copied()
            .filter(|&id| windows.contains_key(&hint_id(id)))
            .collect::<Vec<_>>()
    });
    for &owner in &owners {
        ctx.send_viewport_cmd_to(hint_id(owner), ViewportCommand::Visible(false));
        ctx.send_viewport_cmd_to(owner, ViewportCommand::RequestPaintWhileHidden);
    }
    !owners.is_empty()
}

pub fn end_capture(ctx: &Context) {
    let now = ctx.input(|input| input.time);
    ctx.data_mut(|d| d.insert_temp(suppression_key(), Suppression::UntilMovement(now)));
}

fn suppressed(ctx: &Context, owner: ViewportId) -> bool {
    match ctx.data(|d| d.get_temp::<Suppression>(suppression_key())) {
        Some(Suppression::Capturing) => true,
        Some(Suppression::UntilMovement(end)) => ctx.input_for(owner, |i| {
            // Each window retains its own last pointer event.
            i.pointer.time_since_last_movement() >= (i.time - end) as f32
        }),
        None => false,
    }
}

pub(crate) trait HoverHint {
    fn hint(self, text: impl Into<String>) -> Self;
}

impl HoverHint for Response {
    fn hint(self, text: impl Into<String>) -> Self {
        show(&self, || text.into());
        self
    }
}

pub(crate) fn show(response: &Response, text: impl FnOnce() -> String) {
    let ctx = &response.ctx;
    let owner = ctx.viewport_id();
    if !response.hovered()
        || !response.enabled()
        || suppressed(ctx, owner)
        || ctx.input(|input| input.pointer.any_down() || input.viewport().visible() == Some(false))
    {
        return;
    }
    if host::installed(ctx) {
        host::register(response, text);
        return;
    }
    let style = ctx.global_style();
    let frame = Frame::popup(&style).shadow(egui::Shadow::NONE);
    let margin = frame.total_margin().sum();
    let wrap_width = |area: Rect| {
        style
            .spacing
            .tooltip_width
            .min((area.width() - margin.x).max(1.0))
    };
    let Some((anchor, area)) = WorkAreas::pointer(ctx).filter(|_| !ctx.embed_viewports()) else {
        // Embedded UIs and compositors without global positions need an in-window popup.
        response.clone().on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(wrap_width(ctx.content_rect()));
            ui.add(egui::Label::new(text()).wrap());
        });
        return;
    };

    let id = hint_id(owner);
    let visible = ctx.input(|input| input.raw.viewports.contains_key(&id));
    if !visible && !Tooltip::should_show_tooltip(response, false) {
        return;
    }

    let width = wrap_width(area);
    let color = style.visuals.text_color();
    let message = text();
    let galley =
        ctx.fonts_mut(|fonts| fonts.layout(message, TextStyle::Body.resolve(&style), color, width));
    let size = (galley.size() + margin).ceil();
    let pointer = Rect::from_pos(anchor);
    // Leave one standard control height for the cursor above or below the text.
    let gap = style.spacing.interact_size.y;
    let align = RectAlign::find_best_align(
        [
            RectAlign::BOTTOM_START,
            RectAlign::BOTTOM_END,
            RectAlign::TOP_END,
            RectAlign::TOP_START,
        ]
        .into_iter(),
        area,
        pointer,
        gap,
        size,
    )
    .unwrap_or(RectAlign::BOTTOM_START);
    let position = align
        .align_rect(&pointer, size, gap)
        .min
        .clamp(area.min, (area.max - size).max(area.min));

    let builder = ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_window_type(egui::X11WindowType::Tooltip)
        .with_decorations(false)
        .with_has_shadow(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_taskbar(false)
        .with_always_on_top()
        .with_active(false)
        .with_mouse_passthrough(true)
        .with_position(position)
        .with_inner_size(size);
    ctx.show_viewport_deferred(id, builder, move |ui, _| {
        if suppressed(ui.ctx(), owner) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
            return;
        }
        // Let the native host apply the floating window level after creation.
        if ui.ctx().cumulative_frame_nr() == 0 {
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
        frame.show(ui, |ui| {
            ui.add(egui::Label::new(galley.clone()));
        });
    });
}
