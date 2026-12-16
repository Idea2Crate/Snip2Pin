//! Pin placement and image transformations, independent of native windows.
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use eframe::egui::{self, ColorImage, Pos2, Rect, Vec2};

use crate::{
    capture,
    geometry::{self, PixelRect, Placement},
};

mod bitmap;
pub use bitmap::{
    OcrError, PinBitmap, RecognitionBackend, RecognitionCompletion, RecognitionWorker,
    TextRecognition,
};
mod menu;
pub use menu::MenuCommand;
mod clipboard;
pub use clipboard::{PastedPin, PinClipboard, PreparedPaste, validate_clipboard_image_size};
mod transform;
pub use transform::{CropChange, Orientation};
mod paste;
pub use paste::{ClipboardPlacement, PasteArea};
mod image_text;
pub use image_text::{ImageText, ImageTextSelection, TextCursor, TextLine, TextSpan};

/// The image, edit state, name, and lock of one pin, independent of its window.
pub struct PinContent {
    pub(crate) bitmap: Arc<PinBitmap>,
    pub orientation: Orientation,
    pub name: String,
    pub(crate) edits: Option<Arc<Mutex<crate::editor::Session>>>,
    locked: Arc<AtomicBool>,
}

impl PinContent {
    pub fn new(bitmap: Arc<PinBitmap>) -> Self {
        Self {
            bitmap,
            orientation: Orientation::default(),
            name: String::new(),
            edits: None,
            locked: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn bitmap(&self) -> &Arc<PinBitmap> {
        &self.bitmap
    }

    pub fn edits(&self) -> Option<&Arc<Mutex<crate::editor::Session>>> {
        self.edits.as_ref()
    }

    pub fn locked(&self) -> bool {
        self.locked.load(Ordering::Acquire)
    }

    /// Read the lock from a deferred viewport while the pin still exists.
    pub fn lock_reader(&self) -> impl Fn() -> Option<bool> + use<> {
        let locked = Arc::downgrade(&self.locked);
        move || locked.upgrade().map(|state| state.load(Ordering::Acquire))
    }

    pub fn set_locked(&self, locked: bool) -> bool {
        self.locked.swap(locked, Ordering::AcqRel) != locked
    }

    pub fn can_transform(&self) -> bool {
        !self.locked()
            && self
                .edits()
                .is_none_or(|shared| shared.lock().is_ok_and(|session| !session.is_active()))
    }

    pub fn try_flip(&mut self, horizontal: bool) -> bool {
        if !self.can_transform() {
            return false;
        }
        self.orientation.flip(horizontal);
        true
    }
}

/// Explicit adjustments preserve proportions; Shift selects the faster pace.
pub const FINE_ZOOM_FACTOR: f32 = 1.01;
pub const FAST_ZOOM_FACTOR: f32 = 1.25;
pub const FAST_MOVE_STEPS: i32 = 50;

/// Locking and editing both prevent ordinary window transforms.
pub fn can_transform(locked: bool, editing: bool) -> bool {
    !locked && !editing
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    In,
    Out,
    Original,
    Scale(f32),
    At {
        factor: f32,
        anchor: ZoomAnchor,
    },
    /// Source-pixel regions mapped from the actual native content bounds.
    Crop {
        change: CropChange,
        orientation: Orientation,
    },
}

impl Zoom {
    /// Whether the position participates in the zoom calculation.
    pub fn uses_position(&self) -> bool {
        matches!(self, Self::At { .. } | Self::Crop { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomAnchor {
    pub fraction: [f32; 2],
    /// Fixed screen point in desktop coordinates.
    /// Absent when the host cannot report a global position.
    pub screen: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug)]
pub enum DesktopUnits {
    Points,
    Pixels,
}

impl DesktopUnits {
    /// Desktop units per egui point in the current viewport, including user zoom.
    pub fn viewport_scale(self, ctx: &egui::Context) -> f32 {
        match self {
            Self::Points => ctx.zoom_factor(),
            Self::Pixels => ctx.pixels_per_point(),
        }
    }

    /// Other viewports can have a different native DPI or no reported bounds yet.
    pub fn viewport_bounds(self, viewport: &egui::ViewportInfo, zoom: f32) -> Option<Rect> {
        let scale = match self {
            Self::Points => zoom,
            Self::Pixels => zoom * viewport.native_pixels_per_point?,
        };
        let rect = viewport.inner_rect? * scale;
        (rect.is_finite() && rect.is_positive()).then_some(rect)
    }

    pub fn per_point(self, display_scale: f32) -> f32 {
        match self {
            Self::Points => 1.0,
            Self::Pixels => display_scale,
        }
    }

    /// `pixels_per_point` describes the coordinate space of the window bounds.
    pub fn window_scale(self, pixels_per_point: f32) -> WindowScale {
        WindowScale {
            desktop_units: self,
            pixels_per_point,
        }
    }

    /// Convert frozen capture coordinates to egui points at the actual viewport scale.
    pub fn coordinate_ratio(self, display_scale: f32, zoom: f32, pixels_per_point: f32) -> f32 {
        match self {
            Self::Points => zoom.recip(),
            Self::Pixels => display_scale / pixels_per_point,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WindowScale {
    desktop_units: DesktopUnits,
    pixels_per_point: f32,
}

impl WindowScale {
    fn desktop_units_per_point(self) -> f32 {
        self.desktop_units.per_point(self.pixels_per_point)
    }

    fn native_step(self) -> Option<f32> {
        let scale = self.pixels_per_point;
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let step = self.desktop_units_per_point().recip();
        (step.is_finite() && step > 0.0).then_some(step)
    }
}

/// Size in the same window points as the observed content size.
/// A zoom-in grows the short edge by at least one native step. Original
/// requests one display pixel per source pixel. The host owns size constraints.
pub fn zoom_size(
    current: Vec2,
    original_pixels: [usize; 2],
    scale: WindowScale,
    command: Zoom,
) -> Option<Vec2> {
    if !current.is_finite() || current.min_elem() <= 0.0 || original_pixels.contains(&0) {
        return None;
    }
    let growth_step = scale.native_step()?;
    let growth_factor = growth_step / current.min_elem();
    let size = match command {
        // A one-pixel short edge must grow on the next native size request,
        // rather than rounding a small increase back to the same pixel.
        Zoom::In => current * FINE_ZOOM_FACTOR.max(1.0 + growth_factor),
        Zoom::Out => current * FINE_ZOOM_FACTOR.recip(),
        Zoom::Scale(factor) | Zoom::At { factor, .. } if factor.is_finite() && factor > 0.0 => {
            current
                * if factor > 1.0 {
                    factor.max(1.0 + growth_factor)
                } else {
                    factor
                }
        }
        Zoom::Scale(_) | Zoom::At { .. } => return None,
        Zoom::Original => {
            egui::vec2(original_pixels[0] as f32, original_pixels[1] as f32)
                / scale.pixels_per_point
        }
        Zoom::Crop { change, .. } => change.image_size(current),
    };
    (size.is_finite() && size.min_elem() > 0.0).then_some(size)
}

/// Apply explicit zoom commands to observed content bounds. Gesture anchors are
/// image fractions; quantize native size before deriving the anchored origin.
pub fn zoom_rect(
    mut current: Rect,
    pixels: [usize; 2],
    scale: WindowScale,
    commands: &[Zoom],
) -> Option<Rect> {
    if !current.is_finite() {
        return None;
    }
    for &command in commands {
        let mut size = zoom_size(current.size(), pixels, scale, command)?;
        let origin = match command {
            Zoom::At { anchor, .. } => {
                let fraction = Vec2::from(anchor.fraction);
                if !fraction.is_finite() || fraction.min_elem() < 0.0 || fraction.max_elem() > 1.0 {
                    return None;
                }
                let step = scale.native_step()?;
                size = (size / step).round() * step;
                let point = anchor
                    .screen
                    .map(|point| Pos2::from(point) / scale.desktop_units_per_point())
                    .unwrap_or(current.min + current.size() * fraction);
                point - size * fraction
            }
            Zoom::Crop {
                change,
                orientation,
            } => current.min + change.image_offset(current.size(), orientation),
            _ => current.min,
        };
        current = Rect::from_min_size(origin, size);
        if !current.is_finite() || !current.is_positive() {
            return None;
        }
    }
    Some(current)
}

/// Apply accumulated arrow-key steps to an observed window origin.
pub fn moved_origin(origin: Pos2, steps: [i32; 2], scale: WindowScale) -> Option<Pos2> {
    let delta = egui::vec2(steps[0] as f32, steps[1] as f32) * scale.native_step()?;
    let target = origin + delta;
    (target.is_finite() && target != origin).then_some(target)
}

/// A validated crop and its placement in the frozen capture's coordinates.
pub struct CaptureCrop {
    pixels: Arc<ColorImage>,
    placement: Placement,
    texture: Option<egui::TextureHandle>,
}

impl CaptureCrop {
    pub(crate) fn new(
        source: &Arc<ColorImage>,
        selection: PixelRect,
        surface: Placement,
        source_texture: &egui::TextureHandle,
    ) -> Option<Self> {
        let pixels = capture::crop(source, selection)?;
        let placement = geometry::pin_placement(
            selection,
            source.resolution().map(|side| side as u32),
            surface.position,
            surface.size,
        );
        Some(Self {
            texture: Arc::ptr_eq(source, &pixels).then(|| source_texture.clone()),
            pixels,
            placement,
        })
    }

    /// A whole-display pin can use the texture already drawn by the selection overlay.
    pub fn into_pin(
        self,
        ctx: &egui::Context,
        id: u64,
        work_area: Rect,
        ratio: f32,
    ) -> (PinContent, Rect) {
        let bitmap = if let Some(texture) = self.texture {
            PinBitmap::with_texture(self.pixels, texture)
        } else {
            PinBitmap::upload(ctx, id, self.pixels)
        };
        (
            PinContent::new(bitmap),
            initial_image_rect(self.placement, work_area, ratio),
        )
    }
}

/// Preserve the initial image size; only shrink proportionally to fit the screen.
/// Controls adapt to the image and must never determine its dimensions.
pub fn initial_image_rect(placement: Placement, screen: Rect, ratio: f32) -> Rect {
    let position = Pos2::from(placement.position) * ratio;
    let original = Vec2::from(placement.size) * ratio;
    let (size, origins) = fit_image(original, scale_rect(screen, ratio));
    Rect::from_min_size(origins.clamp(position), size)
}

/// Return the fitted image size and the range of positions where it fits.
fn fit_image(size: Vec2, area: Rect) -> (Vec2, Rect) {
    let size = size * (area.size() / size).min_elem().min(1.0);
    let origins = Rect::from_min_max(area.min, (area.max - size).max(area.min));
    (size, origins)
}

/// Keep a popup in the clicked display, converting native work areas to UI points.
pub fn menu_position(
    anchor: Pos2,
    size: Vec2,
    work_areas: &[Rect],
    fallback: usize,
    units_per_point: f32,
) -> Pos2 {
    let area = work_areas
        .iter()
        .map(|area| *area / units_per_point)
        .find(|area| area.contains(anchor))
        .unwrap_or_else(|| work_areas[fallback] / units_per_point);
    anchor.clamp(area.min, (area.max - size).max(area.min))
}

fn scale_rect(rect: Rect, ratio: f32) -> Rect {
    Rect::from_min_max(rect.min * ratio, rect.max * ratio)
}
