use egui::{ColorImage, Pos2, Rect, Vec2, vec2};
use std::sync::Arc;

/// Orientation is independent of the immutable source pixels and window size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Orientation {
    pub horizontal: bool,
    pub vertical: bool,
}
impl Orientation {
    pub fn flip(&mut self, horizontal: bool) {
        let axis = if horizontal {
            &mut self.horizontal
        } else {
            &mut self.vertical
        };
        *axis = !*axis;
    }

    pub fn uv(self) -> Rect {
        let x = if self.horizontal {
            [1.0, 0.0]
        } else {
            [0.0, 1.0]
        };
        let y = if self.vertical {
            [1.0, 0.0]
        } else {
            [0.0, 1.0]
        };
        Rect::from_min_max(Pos2::new(x[0], y[0]), Pos2::new(x[1], y[1]))
    }
    /// Reuse unchanged or uniquely owned pixels without resampling.
    pub fn image(self, mut image: Arc<ColorImage>) -> Arc<ColorImage> {
        let [width, height] = image.resolution();
        if self == Self::default() || width == 0 || height == 0 {
            return image;
        }
        let pixels = Arc::make_mut(&mut image).pixels_mut();
        if self.horizontal && self.vertical {
            pixels.reverse();
        } else if self.horizontal {
            for row in pixels.chunks_exact_mut(width) {
                row.reverse();
            }
        } else {
            for y in 0..height / 2 {
                let (top, bottom) = pixels.split_at_mut((height - y - 1) * width);
                top[y * width..(y + 1) * width].swap_with_slice(&mut bottom[..width]);
            }
        }
        image
    }
}

/// A change between two regions of the same source image, in source pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropChange {
    from: Rect,
    to: Rect,
}

impl CropChange {
    pub fn new(from: Rect, to: Rect) -> Option<Self> {
        (from != to && from.is_finite() && to.is_finite() && from.is_positive() && to.is_positive())
            .then_some(Self { from, to })
    }

    pub(crate) fn zoom(self, orientation: Orientation) -> super::Zoom {
        super::Zoom::Crop {
            change: self,
            orientation,
        }
    }

    /// Resize without assuming the window manager can report an origin.
    pub(super) fn image_size(self, current: Vec2) -> Vec2 {
        current * self.to.size() / self.from.size()
    }

    /// Position change in window points for the currently displayed direction.
    pub(super) fn image_offset(self, current: Vec2, orientation: Orientation) -> Vec2 {
        let offset = vec2(
            if orientation.horizontal {
                self.from.max.x - self.to.max.x
            } else {
                self.to.min.x - self.from.min.x
            },
            if orientation.vertical {
                self.from.max.y - self.to.max.y
            } else {
                self.to.min.y - self.from.min.y
            },
        );
        current * (offset / self.from.size())
    }
}
