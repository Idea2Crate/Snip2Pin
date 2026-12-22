use super::*;

pub(crate) const IDLE_VISIBILITY: Option<bool> = Some(false);

// A DPI change can resize hidden windows. Passive notices keep their measured size.
pub(crate) fn restore_size(capture: bool) -> bool {
    capture
}

// Keep every HWND transparent until all target displays have painted a visible frame.
pub(crate) fn capture_areas(layers: &BTreeMap<u32, Layer>) -> Option<BTreeMap<u32, egui::Rect>> {
    Some(
        layers
            .iter()
            .map(|(&id, layer)| (id, layer.display.logical_bounds()))
            .collect(),
    )
}

impl LayerPresentation {
    pub(crate) fn needs_frame(&self, display: u32) -> bool {
        !self.visible_ready.contains(&display)
    }
}

pub(crate) fn bounds(
    active: bool,
    display: egui::Rect,
    panel: Option<egui::Rect>,
) -> Option<egui::Rect> {
    // Only map the painted panel for passive notices.
    if active { Some(display) } else { panel }
}

pub(crate) fn builder_bounds(
    ctx: &egui::Context,
    viewport_id: ViewportId,
    display: &Display,
    bounds: egui::Rect,
) -> egui::Rect {
    let native_scale = ctx
        .input(|input| {
            input
                .raw
                .viewports
                .get(&viewport_id)
                .and_then(|viewport| viewport.native_pixels_per_point)
        })
        .unwrap_or(display.scale);
    let ratio = DESKTOP_UNITS.coordinate_ratio(
        display.scale,
        ctx.zoom_factor(),
        native_scale * ctx.zoom_factor(),
    );
    egui::Rect::from_min_max(bounds.min * ratio, bounds.max * ratio)
}

pub(crate) fn hint_rect(local: egui::Rect, _: egui::Rect) -> egui::Rect {
    // Preserve available width and top offset when the HWND shrinks.
    local
}
