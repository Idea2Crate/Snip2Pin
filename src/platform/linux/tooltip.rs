//! X11 has a tooltip window role, but no native tooltip widget in winit.
use eframe::egui::{
    self, Context, Frame, Rect, Response, TextStyle, Tooltip, ViewportBuilder, ViewportCommand,
    ViewportId, emath::RectAlign,
};
use snip2pin::{capture::DESKTOP_UNITS, ui::tooltip};
use std::sync::Arc;

#[cfg(target_os = "linux")]
#[path = "tooltip/probe.rs"]
mod probe;
#[cfg(target_os = "linux")]
#[path = "tooltip/repaint.rs"]
mod repaint;
#[cfg(target_os = "linux")]
pub(crate) use repaint::wait_for_dismissal;

#[cfg(target_os = "linux")]
pub(crate) fn configure(ctx: &Context, areas: impl FnOnce() -> Arc<[Rect]>) {
    if std::env::var_os("S2P_PIN_QA").is_some() {
        ctx.plugin_or_default::<probe::InputProbe>();
    }
    if super::x11::wayland_session() && std::env::var_os("DISPLAY").is_some() {
        configure_xwayland(ctx);
    } else {
        configure_x11(ctx, areas);
    }
}

pub(crate) fn configure_xwayland(ctx: &Context) {
    tooltip::install(ctx, xwayland_hint, repaint_owners);
}

// XWayland can keep reporting the last X11 position after a native Wayland
// surface covers the control. Keep hints inside their owner. If neither a
// leave nor a focus event arrives, expire the hover without polling.
fn xwayland_hint(response: &Response, text: String) {
    let ctx = &response.ctx;
    let (lost_focus, remaining) = ctx.input(|i| {
        (
            i.events.contains(&egui::Event::WindowFocused(false)),
            5.0 - i.pointer.time_since_last_movement(),
        )
    });
    if lost_focus || remaining <= 0.0 {
        tooltip::resume_on_move(ctx);
        return;
    }
    ctx.request_repaint_after_secs(remaining);
    tooltip::inline(response, text);
}

fn repaint_owners(ctx: &Context) -> bool {
    let owners = ctx.input(|i| i.raw.viewports.keys().copied().collect::<Vec<_>>());
    let mut pending = false;
    for owner in owners {
        if ctx.viewport_for(owner, |v| !v.prev_pass.tooltips.widget_tooltips.is_empty()) {
            ctx.request_repaint_of(owner);
            pending = true;
        }
    }
    pending
}

pub(crate) fn configure_x11(ctx: &Context, areas: impl FnOnce() -> Arc<[Rect]>) {
    #[cfg(target_os = "linux")]
    ctx.plugin_or_default::<repaint::Repaint>();
    let areas = areas();
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, areas));
    tooltip::install(ctx, show, dismiss);
}

fn pointer(ctx: &Context) -> Option<(egui::Pos2, Rect)> {
    let point =
        ctx.input(|i| Some(i.viewport().inner_rect?.min + i.pointer.hover_pos()?.to_vec2()))?;
    let scale = DESKTOP_UNITS.viewport_scale(ctx);
    let areas = ctx.data(|d| d.get_temp::<Arc<[Rect]>>(egui::Id::NULL))?;
    let area = areas.iter().map(|r| *r / scale).min_by(|a, b| {
        a.distance_sq_to_pos(point)
            .total_cmp(&b.distance_sq_to_pos(point))
    })?;
    Some((point, area))
}

fn hint_id(owner: ViewportId) -> ViewportId {
    ViewportId::from_hash_of(("pointer-tooltip", owner))
}

fn dismiss(ctx: &Context) -> bool {
    let owners = ctx.input(|i| {
        let windows = &i.raw.viewports;
        windows
            .keys()
            .copied()
            .filter(|&id| windows.contains_key(&hint_id(id)))
            .collect::<Vec<_>>()
    });
    #[cfg(target_os = "linux")]
    if !owners.is_empty() {
        ctx.plugin::<repaint::Repaint>().lock().watch();
    }
    for &owner in &owners {
        ctx.send_viewport_cmd_to(hint_id(owner), ViewportCommand::Visible(false));
        ctx.send_viewport_cmd_to(owner, ViewportCommand::RequestPaintWhileHidden);
    }
    !owners.is_empty()
}

fn show(response: &Response, text: String) {
    let ctx = &response.ctx;
    let owner = ctx.viewport_id();
    let Some((anchor, area)) = pointer(ctx) else {
        tooltip::inline(response, text);
        return;
    };
    let id = hint_id(owner);
    let registered = ctx.input(|i| i.raw.viewports.contains_key(&id));
    if !registered && !Tooltip::should_show_tooltip(response, false) {
        return;
    }
    // Create the window hidden. Set its input policy before the WM can map it.
    if !registered {
        ctx.request_repaint();
    }
    #[cfg(target_os = "linux")]
    if registered
        && ctx.viewport_for(id, |v| v.builder.visible == Some(false))
        && refuse_focus().is_err()
    {
        tooltip::install(ctx, tooltip::inline, repaint_owners);
        tooltip::inline(response, text);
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
    let galley =
        ctx.fonts_mut(|fonts| fonts.layout(text, TextStyle::Body.resolve(&style), color, width));
    let size = (galley.size() + margin).ceil();
    let pointer = Rect::from_pos(anchor);
    // Leave one standard control height for the cursor above or below the text.
    let gap = style.spacing.interact_size.y;
    let align =
        RectAlign::find_best_align(RectAlign::MENU_ALIGNS.into_iter(), area, pointer, gap, size)
            .unwrap_or(RectAlign::BOTTOM_START);
    let position = align
        .align_rect(&pointer, size, gap)
        .min
        .clamp(area.min, (area.max - size).max(area.min));

    let builder = ViewportBuilder::default()
        .with_window_type(egui::X11WindowType::Tooltip)
        .with_visible(registered)
        .with_decorations(false)
        .with_has_shadow(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_taskbar(false)
        .with_active(false)
        .with_mouse_passthrough(true)
        .with_position(position)
        .with_inner_size(size);
    ctx.show_viewport_deferred(id, builder, move |ui, _| {
        if tooltip::suppressed(ui.ctx()) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
            return;
        }
        frame.show(ui, |ui| {
            ui.add(egui::Label::new(galley.clone()));
        });
    });
}

// An unmapped winit window is a direct child of the root, not yet a WM client.
// with_active(false) alone does not prevent subsequent focus transfers.
#[cfg(target_os = "linux")]
fn refuse_focus() -> Result<(), Box<dyn std::error::Error>> {
    use super::{property_value, x11::existing_atom};
    use x11rb::{
        connection::Connection,
        properties::WmHints,
        protocol::xproto::{AtomEnum, ConnectionExt, MapState},
    };

    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let pid = existing_atom(&connection, b"_NET_WM_PID")?;
    let kind = existing_atom(&connection, b"_NET_WM_WINDOW_TYPE")?;
    let tooltip = existing_atom(&connection, b"_NET_WM_WINDOW_TYPE_TOOLTIP")?;
    let children = connection.query_tree(root)?.reply()?.children;
    for window in children.into_iter().rev() {
        if property_value(&connection, window, pid, AtomEnum::CARDINAL) == Some(std::process::id())
            && property_value(&connection, window, kind, AtomEnum::ATOM) == Some(tooltip)
            && connection.get_window_attributes(window)?.reply()?.map_state == MapState::UNMAPPED
        {
            let mut hints = WmHints::get(&connection, window)?
                .reply()?
                .unwrap_or_default();
            hints.input = Some(false);
            hints.set(&connection, window)?.check()?;
            return Ok(());
        }
    }
    Err("no unmapped tooltip".into())
}
