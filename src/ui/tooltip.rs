//! Shared pointer hints for native windows and the virtual desktop.
use egui::{
    Frame, Rect, Response, TextStyle, Tooltip, ViewportBuilder, ViewportId, emath::RectAlign,
};

#[path = "../platform/tooltip.rs"]
mod placement;
pub use placement::WorkAreas;

pub const WINDOW_TITLE: &str = "Snip2Pin · Tooltip";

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
    if !response.hovered() || !response.enabled() || ctx.input(|input| input.pointer.any_down()) {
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

    let id = ViewportId::from_hash_of(("pointer-tooltip", ctx.viewport_id()));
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
        // Let the native host apply the floating window level after creation.
        if ui.ctx().cumulative_frame_nr() == 0 {
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
        frame.show(ui, |ui| {
            ui.add(egui::Label::new(galley.clone()));
        });
    });
}
