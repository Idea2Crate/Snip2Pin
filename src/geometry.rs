use egui::Rect;

/// Choose by visible overlap, then by distance from the image center.
pub(crate) fn best_work_area(
    image: Rect,
    areas: impl Iterator<Item = (usize, Rect)>,
) -> Option<usize> {
    if !image.is_finite() || !image.is_positive() {
        return None;
    }
    let center = image.center();
    areas
        .filter(|(_, area)| area.is_finite() && area.is_positive())
        .max_by(|(_, left), (_, right)| {
            left.intersect(image)
                .area()
                .total_cmp(&right.intersect(image).area())
                .then_with(|| {
                    right
                        .distance_sq_to_pos(center)
                        .total_cmp(&left.distance_sq_to_pos(center))
                })
        })
        .map(|(index, _)| index)
}

/// A rectangle in physical image pixels; callers must check source bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Expand selection edges to the source-pixel grid representable by the native
/// window. Both preview and crop use this rectangle; source bounds take priority
/// when the image extent is not a whole number of grid steps.
pub fn selection_with_step(
    start: [f64; 2],
    end: [f64; 2],
    viewport: [f64; 2],
    pixels: [u32; 2],
    pixel_step: [u32; 2],
) -> Option<PixelRect> {
    selection_on_grid(start, end, viewport, pixels, pixel_step, 0.0)
}

pub(crate) fn selection_on_grid(
    start: [f64; 2],
    end: [f64; 2],
    viewport: [f64; 2],
    pixels: [u32; 2],
    pixel_step: [u32; 2],
    relative_error: f64,
) -> Option<PixelRect> {
    if pixel_step.contains(&0) {
        return None;
    }
    // Correct egui's f32 round-off at a grid line without collapsing a thin drag.
    map_selection(start, end, viewport, pixels, |axis, first, last| {
        let step = f64::from(pixel_step[axis]);
        let limit = (last - first) / 4.0;
        let first = first + (first * relative_error).min(limit);
        let last = last - (last * relative_error).min(limit);
        ((first / step).floor() * step, (last / step).ceil() * step)
    })
}

/// Snap visible window edges to the nearest pixel of a composited screenshot.
pub(crate) fn selection_to_nearest_pixel(
    start: [f64; 2],
    end: [f64; 2],
    viewport: [f64; 2],
    pixels: [u32; 2],
) -> Option<PixelRect> {
    map_selection(start, end, viewport, pixels, |_, first, last| {
        (first.round(), last.round())
    })
}

fn map_selection(
    start: [f64; 2],
    end: [f64; 2],
    viewport: [f64; 2],
    pixels: [u32; 2],
    snap: impl Fn(usize, f64, f64) -> (f64, f64),
) -> Option<PixelRect> {
    if !start
        .into_iter()
        .chain(end)
        .chain(viewport)
        .all(f64::is_finite)
        || viewport.into_iter().any(|v| v <= 0.0)
        || pixels.contains(&0)
    {
        return None;
    }
    let mut low = [0; 2];
    let mut high = [0; 2];
    for axis in 0..2 {
        let first = start[axis].min(end[axis]).clamp(0.0, viewport[axis]);
        let last = start[axis].max(end[axis]).clamp(0.0, viewport[axis]);
        if first >= last {
            return None;
        }
        // The viewport ratio already includes HiDPI scaling.
        let ratio = f64::from(pixels[axis]) / viewport[axis];
        let (first, last) = snap(axis, first * ratio, last * ratio);
        let extent = f64::from(pixels[axis]);
        low[axis] = first.min(extent) as u32;
        high[axis] = last.min(extent) as u32;
    }
    let width = high[0].saturating_sub(low[0]);
    let height = high[1].saturating_sub(low[1]);
    (width > 0 && height > 0).then_some(PixelRect {
        x: low[0],
        y: low[1],
        width,
        height,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub position: [f32; 2],
    pub size: [f32; 2],
}

/// Preserve the selected region's desktop position and displayed size. Image
/// dimensions and screen points are independent (Retina, mixed DPI, demo data).
pub fn pin_placement(
    rect: PixelRect,
    pixels: [u32; 2],
    screen_origin: [f32; 2],
    screen_size: [f32; 2],
) -> Placement {
    let ratio = [
        screen_size[0] / pixels[0] as f32,
        screen_size[1] / pixels[1] as f32,
    ];
    Placement {
        position: [
            screen_origin[0] + rect.x as f32 * ratio[0],
            screen_origin[1] + rect.y as f32 * ratio[1],
        ],
        size: [rect.width as f32 * ratio[0], rect.height as f32 * ratio[1]],
    }
}
