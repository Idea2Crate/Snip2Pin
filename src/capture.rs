use std::sync::Arc;

use eframe::egui::ColorImage;

use crate::geometry::PixelRect;

mod windows;
pub use windows::{CaptureSurface, WindowBounds};

#[cfg(not(target_arch = "wasm32"))]
#[path = "platform/desktop/capture.rs"]
mod native;
#[cfg(not(target_arch = "wasm32"))]
mod worker;
#[cfg(not(target_arch = "wasm32"))]
pub use {
    native::{DESKTOP_UNITS, Display, Snapshot, capture_permission, desktop, displays},
    worker::Worker,
};

/// Full-image selections share the original allocation.
pub fn crop(image: &Arc<ColorImage>, rect: PixelRect) -> Option<Arc<ColorImage>> {
    let right = rect.x.checked_add(rect.width)?;
    let bottom = rect.y.checked_add(rect.height)?;
    let [width, height] = image.resolution();
    if rect.width == 0 || rect.height == 0 || right as usize > width || bottom as usize > height {
        return None;
    }
    if rect.x == 0 && rect.y == 0 && right as usize == width && bottom as usize == height {
        return Some(image.clone());
    }
    let origin = [rect.x, rect.y].map(|value| value as usize);
    let size = [rect.width, rect.height].map(|value| value as usize);
    Some(Arc::new(image.region_by_pixels(origin, size)))
}
