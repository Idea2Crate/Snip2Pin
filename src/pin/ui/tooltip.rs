use super::Interaction;
use egui::{Frame, Response, TextStyle, Tooltip, ViewportBuilder, ViewportId, pos2};

pub(super) fn show(response: &Response, interaction: Interaction, text: impl FnOnce() -> String) {
    let ctx = &response.ctx;
    let pointer = ctx.input(|input| input.pointer.hover_pos());
    let location = interaction.space.origin.zip(pointer);
    let Some(((origin, point), area)) = location
        .zip(interaction.tooltip_area)
        .filter(|_| !ctx.embed_viewports())
    else {
        // Some compositors do not expose global window positions.
        Tooltip::for_enabled(response).at_pointer().show(|ui| {
            super::super::tooltip(ui, &text());
        });
        return;
    };

    let id = ViewportId::from_hash_of(("pin-tooltip", ctx.viewport_id()));
    let visible = ctx.input(|input| input.raw.viewports.contains_key(&id));
    if !response.enabled() || (!visible && !Tooltip::should_show_tooltip(response, false)) {
        return;
    }

    let style = ctx.global_style();
    let frame = Frame::popup(&style).shadow(egui::Shadow::NONE);
    let margin = frame.total_margin().sum();
    let width = style
        .spacing
        .tooltip_width
        .min((area.width() - margin.x).max(1.0));
    let color = style.visuals.text_color();
    let message = text();
    let galley =
        ctx.fonts_mut(|fonts| fonts.layout(message, TextStyle::Body.resolve(&style), color, width));
    let size = (galley.size() + margin).ceil();
    let anchor = origin + point.to_vec2();
    let below = anchor.y + 18.0;
    let y = if below + size.y <= area.bottom() {
        below
    } else {
        anchor.y - size.y - 6.0
    };
    let position = pos2(anchor.x + 8.0, y).clamp(area.min, (area.max - size).max(area.min));
    let builder = ViewportBuilder::default()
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
        let content = ui.max_rect() - frame.total_margin();
        ui.painter().add(frame.paint(content));
        ui.painter().galley(content.min, galley.clone(), color);
    });
}
