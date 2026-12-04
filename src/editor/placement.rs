//! Editor controls stay on the screen containing the largest visible image area.
use egui::{Pos2, Rect, Vec2};

use crate::geometry::best_work_area;

/// Image and its selected work area in UI points.
#[derive(Clone, Copy)]
pub struct EditorPlacement {
    image: Rect,
    work_area: Rect,
}

impl EditorPlacement {
    /// Select the work area in host coordinates before converting to UI points.
    pub fn new(image: Rect, work_areas: &[Rect], units_per_point: f32) -> Option<Self> {
        if !units_per_point.is_finite() || units_per_point <= 0.0 {
            return None;
        }
        let area = best_work_area(image, work_areas.iter().copied().enumerate())?;
        Some(Self {
            image: image / units_per_point,
            work_area: work_areas[area] / units_per_point,
        })
    }

    fn allowed_origins(self, size: Vec2) -> Option<Rect> {
        let area = self.work_area;
        if !size.is_finite()
            || size.min_elem() <= 0.0
            || area.width() < size.x
            || area.height() < size.y
        {
            return None;
        }
        Some(Rect::from_min_max(area.min, area.max - size))
    }

    /// Prefer image-exterior space and fall back to the screen top.
    pub fn toolbar_position(self, size: Vec2, gap: f32, preferred: Option<Pos2>) -> Option<Pos2> {
        let origins = self.allowed_origins(size)?;
        if let Some(position) = preferred.filter(|point| point.is_finite()) {
            return Some(origins.clamp(position));
        }
        let image = self.image;
        let fallback = Pos2::new(image.center().x - size.x / 2.0, origins.top() + gap);
        Some(
            beside(image, origins, size, gap, &[image.expand(gap)])
                .unwrap_or_else(|| origins.clamp(fallback)),
        )
    }

    /// Keep the full toolbar on the image's screen, including positions over the image.
    pub fn constrain_toolbar(self, size: Vec2, requested: Pos2) -> Option<Pos2> {
        if !requested.is_finite() {
            return None;
        }
        Some(self.allowed_origins(size)?.clamp(requested))
    }

    /// Stay beside the toolbar and cover the image only when needed.
    pub fn style_position(self, toolbar: Rect, size: Vec2, gap: f32) -> Option<Pos2> {
        if !toolbar.is_finite() || !toolbar.is_positive() {
            return None;
        }
        let origins = self.allowed_origins(size)?;
        let margin = toolbar.expand(gap);
        beside(
            toolbar,
            origins,
            size,
            gap,
            &[margin, self.image.expand(gap)],
        )
        .or_else(|| beside(toolbar, origins, size, gap, &[margin]))
    }
}

fn beside(anchor: Rect, origins: Rect, size: Vec2, gap: f32, avoid: &[Rect]) -> Option<Pos2> {
    let mut best = None;
    let center = anchor.center() - size / 2.0;
    for candidate in [
        Pos2::new(center.x, anchor.max.y + gap),
        Pos2::new(center.x, anchor.min.y - gap - size.y),
        Pos2::new(anchor.max.x + gap, center.y),
        Pos2::new(anchor.min.x - gap - size.x, center.y),
    ] {
        let origin = origins.clamp(candidate);
        let rect = Rect::from_min_size(origin, size);
        if avoid
            .iter()
            .any(|other| rect.intersect(*other).is_positive())
        {
            continue;
        }
        let distance = origin.distance_sq(candidate);
        if best.is_none_or(|(score, _)| distance < score) {
            best = Some((distance, origin));
        }
    }
    best.map(|(_, point)| point)
}
