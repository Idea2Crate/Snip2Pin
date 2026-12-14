//! Placement for the current clipboard image only; no source pixels or history.
use egui::{Pos2, Rect, Vec2};

use crate::geometry::best_work_area;

/// Cascade duplicates by one small logical step, independent of display density.
const PASTE_OFFSET_POINTS: f32 = 16.0;

pub struct PasteArea {
    pub bounds: Rect,
    /// Image pixels per desktop unit when displaying the source at original size.
    pub pixels_per_unit: f32,
    /// Desktop units per logical point for the cascade offset.
    pub units_per_point: f32,
}

#[derive(Default)]
pub struct ClipboardPlacement(Option<Source>);

struct Source {
    bounds: Rect,
    next_offset: u32,
}

struct CascadeAxis {
    travel: [f32; 2],
    first_slots: u64,
    slots: u64,
}

impl CascadeAxis {
    fn new(origin: f32, min: f32, max: f32, step: f32) -> Self {
        let after = max - origin;
        let before = origin - min;
        // Prefer right or down, then turn inward near an edge.
        let travel = if after < step && before > after {
            [-before, after]
        } else {
            [after, -before]
        };
        let [first_slots, second_slots] = travel.map(|distance| {
            let room = distance.abs();
            if room > 0.0 {
                u64::from((room / step).floor().max(1.0) as u32)
            } else {
                0
            }
        });
        Self {
            travel,
            first_slots,
            slots: 1 + first_slots + second_slots,
        }
    }

    fn offset(&self, index: u64, step: f32) -> f32 {
        if index == 0 {
            return 0.0;
        }
        let (distance, index) = if index <= self.first_slots {
            (self.travel[0], index)
        } else {
            (self.travel[1], index - self.first_slots)
        };
        (step * index as f32).min(distance.abs()).copysign(distance)
    }
}

fn cascade(origin: Pos2, min: Pos2, max: Pos2, step: f32, count: u32) -> Pos2 {
    let axes = [0, 1].map(|axis| CascadeAxis::new(origin[axis], min[axis], max[axis], step));
    let slots = axes.each_ref().map(|axis| axis.slots);
    let capacity = slots[0].saturating_mul(slots[1]);
    let index = if count > 0 && capacity > 1 {
        1 + u64::from(count - 1) % (capacity - 1)
    } else {
        0
    };
    // Start with diagonal offsets. Each pass across the longer axis moves the
    // other axis by one slot so the grid is exhausted before a pair repeats.
    let major = usize::from(slots[1] > slots[0]);
    let minor = 1 - major;
    let across = index % slots[major];
    let down = (across + index / slots[major]) % slots[minor];
    let mut position = origin;
    position[major] += axes[major].offset(across, step);
    position[minor] += axes[minor].offset(down, step);
    position.clamp(min, max)
}

impl ClipboardPlacement {
    /// Start a new cascade from the geometry observed at copy time.
    pub fn from_copy(bounds: Option<Rect>, cut: bool) -> Self {
        let source = bounds
            .filter(|rect| rect.is_finite() && rect.is_positive())
            .map(|bounds| Source {
                bounds,
                next_offset: u32::from(!cut),
            });
        Self(source)
    }

    /// All rectangles use the host's desktop units. Return one initial placement;
    /// the window system remains authoritative after creation.
    pub fn paste(
        &mut self,
        pixels: [usize; 2],
        areas: &[PasteArea],
        fallback: usize,
    ) -> Option<(usize, Rect)> {
        let source = self.0.as_ref();
        let pixels = Vec2::from(pixels.map(|side| side as f32));
        let image_size = |area: &PasteArea| pixels / area.pixels_per_unit;
        let valid = |area: &PasteArea| {
            let size = image_size(area);
            area.bounds.is_finite()
                && area.bounds.is_positive()
                && size.is_finite()
                && size.min_elem() > 0.0
                && area.units_per_point.is_finite()
                && area.units_per_point > 0.0
        };
        let selected = if let Some(source) = source {
            best_work_area(
                source.bounds,
                areas
                    .iter()
                    .enumerate()
                    .filter_map(|(index, area)| valid(area).then_some((index, area.bounds))),
            )
        } else {
            areas
                .get(fallback)
                .filter(|area| valid(area))
                .map(|_| fallback)
                .or_else(|| areas.iter().position(valid))
        }?;
        let area = &areas[selected];
        let size = source.map_or_else(|| image_size(area), |source| source.bounds.size());
        let (size, origins) = super::fit_image(size, area.bounds);
        let position = if let Some(source) = source {
            let origin = origins.clamp(source.bounds.min);
            let step = PASTE_OFFSET_POINTS * area.units_per_point;
            cascade(origin, origins.min, origins.max, step, source.next_offset)
        } else {
            area.bounds.center() - size / 2.0
        };
        let bounds = Rect::from_min_size(position, size);
        if let Some(source) = &mut self.0 {
            source.next_offset = source.next_offset.saturating_add(1);
        } else {
            // The first external paste becomes the anchor for repeated pastes.
            self.0 = Some(Source {
                bounds,
                next_offset: 1,
            });
        }
        Some((selected, bounds))
    }
}
