//! Convert host work areas to the current egui viewport's point coordinates.
use crate::pin::DesktopUnits;
use egui::{Context, Id, Pos2, Rect, ViewportId};
use std::sync::Arc;

#[cfg(target_os = "macos")]
#[path = "macos/tooltip.rs"]
mod native;
#[cfg(target_os = "macos")]
pub(crate) use native::is_frontmost;

#[cfg(not(target_os = "macos"))]
pub(crate) fn is_frontmost(_: &Context, _: Pos2) -> bool {
    // These hosts route hover to the exposed window.
    true
}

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
        ctx.data_mut(|data| data.insert_temp(Self::key(), self));
    }

    pub(crate) fn pointer(ctx: &Context) -> Option<(Pos2, Rect)> {
        let host = ctx.data(|data| data.get_temp::<Self>(Self::key()))?;
        let (pointer, origin) = ctx.input(|input| {
            (
                input.pointer.hover_pos(),
                input.viewport().inner_rect.map(|r| r.min),
            )
        });
        let point = pointer?;
        match host {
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
                let scale = units.viewport_scale(ctx);
                let area = areas.iter().map(|r| *r / scale).min_by(|a, b| {
                    a.distance_sq_to_pos(anchor)
                        .total_cmp(&b.distance_sq_to_pos(anchor))
                })?;
                Some((anchor, area))
            }
        }
    }
}
