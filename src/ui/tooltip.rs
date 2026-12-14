//! Shared pointer hints for native windows and the virtual desktop.
use crate::pin::DesktopUnits;
use egui::{
    Context, Frame, Id, Pos2, Rect, Response, TextStyle, Tooltip, ViewportBuilder, ViewportId, pos2,
};
use std::sync::Arc;

pub const WINDOW_TITLE: &str = "Snip2Pin · Tooltip";

/// Hosts publish their layout on startup and display changes. Convert to the
/// hovered viewport's points at display time so moving between DPIs stays correct.
#[derive(Clone)]
pub enum WorkAreas {
    Desktop(Arc<[Rect]>, DesktopUnits),
    Canvas,
}

impl WorkAreas {
    fn key() -> Id {
        Id::unique("tooltip-work-areas")
    }

    pub fn install(self, ctx: &Context) {
        if matches!(self, Self::Canvas) {
            ctx.on_end_pass("pointer hint", Arc::new(paint_canvas));
        }
        ctx.data_mut(|data| data.insert_temp(Self::key(), self));
    }

    fn location(&self, ctx: &Context) -> Option<(Pos2, Rect)> {
        let (pointer, origin) = ctx.input(|input| {
            (
                input.pointer.hover_pos(),
                input.viewport().inner_rect.map(|r| r.min),
            )
        });
        let point = pointer?;
        match self {
            Self::Canvas => {
                let area = ctx.viewport_for(ViewportId::ROOT, |root| root.input.viewport_rect());
                let origin = if ctx.viewport_id() == ViewportId::ROOT {
                    Pos2::ZERO
                } else {
                    origin?
                };
                Some((origin + point.to_vec2(), area))
            }
            Self::Desktop(areas, units) => {
                let anchor = origin? + point.to_vec2();
                let scale = match units {
                    DesktopUnits::Points => ctx.zoom_factor(),
                    DesktopUnits::Pixels => ctx.pixels_per_point(),
                };
                let area = areas.iter().map(|r| *r / scale).min_by(|a, b| {
                    a.distance_sq_to_pos(anchor)
                        .total_cmp(&b.distance_sq_to_pos(anchor))
                })?;
                Some((anchor, area))
            }
        }
    }
}

// Virtual windows are clipped by their host, including nested windows. Paint
// once after all of them, without registering any interactive area.
fn paint_canvas(ui: &mut egui::Ui) {
    let ctx = ui.ctx();
    if ctx.viewport_id() != ViewportId::ROOT {
        return;
    }
    let key = WorkAreas::key();
    let pending = ctx.data_mut(|data| {
        let hint = data.remove_temp::<(ViewportId, Vec<egui::Shape>)>(key);
        if let Some((owner, _)) = &hint {
            data.insert_temp(key, *owner);
        } else {
            data.remove::<ViewportId>(key);
        }
        hint
    });
    if let Some((_, shapes)) = pending {
        ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, key))
            .extend(shapes);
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
    if !response.hovered() || !response.enabled() || ctx.input(|input| input.pointer.any_down()) {
        return;
    }
    let host = ctx.data(|data| data.get_temp::<WorkAreas>(WorkAreas::key()));
    let Some((anchor, area)) = host
        .as_ref()
        .and_then(|host| host.location(ctx))
        .filter(|_| !ctx.embed_viewports())
    else {
        // Embedded UIs and compositors without global positions need an in-window popup.
        Tooltip::for_enabled(response).at_pointer().show(|ui| {
            let margin = Frame::popup(ui.style()).total_margin().sum().x;
            let width = (ui.ctx().content_rect().width() - margin).max(0.0);
            ui.set_max_width(width.min(ui.spacing().tooltip_width));
            ui.add(egui::Label::new(text()).wrap());
        });
        return;
    };

    let canvas = matches!(host, Some(WorkAreas::Canvas));
    let owner = ctx.viewport_id();
    let id = ViewportId::from_hash_of(("pointer-tooltip", owner));
    let visible = if canvas {
        ctx.data(|data| data.get_temp::<ViewportId>(WorkAreas::key()) == Some(owner))
    } else {
        ctx.input(|input| input.raw.viewports.contains_key(&id))
    };
    if !visible && !Tooltip::should_show_tooltip(response, false) {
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
    let below = anchor.y + 18.0;
    let y = if below + size.y <= area.bottom() {
        below
    } else {
        anchor.y - size.y - 6.0
    };
    let position = pos2(anchor.x + 8.0, y).clamp(area.min, (area.max - size).max(area.min));
    let origin = if canvas { position } else { Pos2::ZERO };
    let content = Rect::from_min_size(origin, size) - frame.total_margin();
    let background = frame.paint(content);
    let label = egui::Shape::galley(content.min, galley, color);
    if canvas {
        ctx.data_mut(|data| data.insert_temp(WorkAreas::key(), (owner, vec![background, label])));
        return;
    }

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
        ui.painter().add(background.clone());
        ui.painter().add(label.clone());
    });
}
