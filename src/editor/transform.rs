//! Axis-aligned affine matrices from annotation-local coordinates to source pixels.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub scale: Vec2,
    pub translation: Vec2,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            scale: Vec2::splat(1.0),
            translation: Vec2::ZERO,
        }
    }
}

impl Transform {
    pub fn point(self, point: Pos2) -> Pos2 {
        (point.to_vec2() * self.scale + self.translation).to_pos2()
    }
    pub fn vector(self, vector: Vec2) -> Vec2 {
        vector * self.scale
    }
    pub fn rect(self, rect: Rect) -> Rect {
        Rect::from_two_pos(self.point(rect.min), self.point(rect.max))
    }
    pub fn inverse(self) -> Self {
        Self {
            scale: Vec2::splat(1.0) / self.scale,
            translation: -self.translation / self.scale,
        }
    }
}

impl View {
    /// Snapshot the inverse view without its window origin. Existing annotations
    /// keep their own snapshot when this view later changes size or direction.
    pub fn local_to_source(self) -> Transform {
        Transform {
            scale: self.pixels.size() / self.image.size()
                * Vec2::new(
                    if self.orientation.horizontal {
                        -1.0
                    } else {
                        1.0
                    },
                    if self.orientation.vertical { -1.0 } else { 1.0 },
                ),
            translation: self.pixel(self.image.min).to_vec2(),
        }
    }
    pub fn mark_point(self, mark: &Mark, point: Pos2) -> Pos2 {
        self.point(mark.transform.point(point))
    }
    pub fn mark_scale(self, mark: &Mark) -> Vec2 {
        self.image.size() / self.pixels.size() * mark.transform.scale.abs()
    }
}
