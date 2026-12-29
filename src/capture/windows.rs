//! Map frozen window bounds to selectable regions of the captured image.
use crate::geometry::{self, PixelRect, Placement};
use egui::{Pos2, Rect};

#[derive(Clone, Copy, Debug)]
pub struct WindowBounds {
    /// Same coordinates as the surface being captured.
    pub origin: [f64; 2],
    pub size: [f64; 2],
}

impl From<Rect> for WindowBounds {
    fn from(rect: Rect) -> Self {
        let origin = [f64::from(rect.min.x), f64::from(rect.min.y)];
        Self {
            origin,
            size: [
                f64::from(rect.max.x) - origin[0],
                f64::from(rect.max.y) - origin[1],
            ],
        }
    }
}

/// Coordinates and pixel grid of a single captured surface.
pub struct CaptureSurface {
    bounds: WindowBounds,
    units_per_point: f32,
    native_pixel_step: Option<[u32; 2]>,
}

impl CaptureSurface {
    /// Native windows expand to the source-pixel grid the host can represent.
    pub fn native(bounds: WindowBounds, units_per_point: f32, pixel_step: [u32; 2]) -> Self {
        Self {
            bounds,
            units_per_point,
            native_pixel_step: Some(pixel_step),
        }
    }

    /// Composited window edges snap to the nearest pixel of the captured canvas.
    pub fn composited(bounds: Rect) -> Self {
        Self {
            bounds: bounds.into(),
            units_per_point: 1.0,
            native_pixel_step: None,
        }
    }

    pub(crate) fn placement(&self) -> Placement {
        let to_points = |value: f64| value as f32 / self.units_per_point;
        Placement {
            position: self.bounds.origin.map(to_points),
            size: self.bounds.size.map(to_points),
        }
    }

    /// Convert a drag using the current drawn bounds and the captured pixel grid.
    pub(crate) fn drag_region(
        &self,
        bounds: Rect,
        start: Pos2,
        end: Pos2,
        pixels: [u32; 2],
    ) -> Option<PixelRect> {
        let components = |v: egui::Vec2| [f64::from(v.x), f64::from(v.y)];
        geometry::selection_on_grid(
            components(start - bounds.min),
            components(end - bounds.min),
            components(bounds.size()),
            pixels,
            self.native_pixel_step.unwrap_or([1, 1]),
            f64::from(f32::EPSILON),
        )
    }

    /// Map window targets in front-to-back order, clipping to the captured surface.
    pub(crate) fn window_regions(
        &self,
        windows: impl IntoIterator<Item = WindowBounds>,
        pixels: [u32; 2],
    ) -> Vec<PixelRect> {
        let surface = self.bounds;
        windows
            .into_iter()
            .filter_map(|window| {
                if window.size.into_iter().any(|side| side <= 0.0) {
                    return None;
                }
                let start = std::array::from_fn(|axis| window.origin[axis] - surface.origin[axis]);
                let end = std::array::from_fn(|axis| start[axis] + window.size[axis]);
                match self.native_pixel_step {
                    Some(step) => {
                        geometry::selection_with_step(start, end, surface.size, pixels, step)
                    }
                    None => geometry::selection_to_nearest_pixel(start, end, surface.size, pixels),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nonempty_drag_next_to_a_pixel_edge_keeps_its_width() {
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(3840.0, 2160.0));
        let surface = CaptureSurface::composited(bounds);
        let a = egui::pos2(3000.0, 100.0);
        let b = egui::pos2(a.x.next_up(), 110.0);
        for (start, end) in [(a, b), (b, a)] {
            let rect = surface
                .drag_region(bounds, start, end, [3840, 2160])
                .unwrap();
            assert_eq!((rect.x, rect.width), (3000, 1));
        }
    }

    #[test]
    fn window_regions_clip_in_native_coordinates_and_use_the_same_source_grid_as_dragging() {
        let display = CaptureSurface::native(
            WindowBounds {
                origin: [-1000.0, 200.0],
                size: [1000.0, 800.0],
            },
            1.0,
            [2, 2],
        );
        let window = WindowBounds {
            origin: [-1050.5, 250.5],
            size: [250.0, 100.0],
        };
        assert_eq!(
            display.window_regions([window], [2000, 1600]),
            [PixelRect {
                x: 0,
                y: 100,
                width: 400,
                height: 202,
            }]
        );
        for window in [
            WindowBounds {
                origin: [0.0, 200.0],
                size: [100.0, 100.0],
            },
            WindowBounds {
                origin: [-900.0, 200.0],
                size: [0.0, 100.0],
            },
            WindowBounds {
                origin: [f64::NAN, 200.0],
                size: [100.0, 100.0],
            },
        ] {
            assert!(display.window_regions([window], [2000, 1600]).is_empty());
        }
    }

    #[test]
    fn composited_windows_preserve_order_and_snap_to_rendered_pixel_edges() {
        let windows = [
            Rect::from_min_size(egui::pos2(710.0, 570.0), egui::vec2(300.0, 100.0)),
            Rect::from_min_size(egui::pos2(30.125, 50.375), egui::vec2(200.0, 150.0)),
            Rect::from_min_size(egui::pos2(-100.0, -100.0), egui::Vec2::splat(10.0)),
        ];
        let surface = Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(800.0, 600.0));
        assert_eq!(
            CaptureSurface::composited(surface)
                .window_regions(windows.map(WindowBounds::from), [1600, 1200]),
            [
                PixelRect {
                    x: 1400,
                    y: 1100,
                    width: 200,
                    height: 100,
                },
                PixelRect {
                    x: 40,
                    y: 61,
                    width: 400,
                    height: 300,
                },
            ]
        );
    }
}
