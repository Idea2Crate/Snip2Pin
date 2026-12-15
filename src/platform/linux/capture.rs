use super::{DesktopUnits, WindowBounds};

#[path = "windows.rs"]
mod windows;
pub(super) use windows::visible;

pub const DESKTOP_UNITS: DesktopUnits = DesktopUnits::Pixels;
pub(super) const PARALLEL_DISPLAYS: bool = false;

pub fn capture_permission() -> bool {
    true
}

// xcap divides XRandR coordinates by Xft scale. Restore physical pixels.
pub(super) fn units(scale: f32) -> f32 {
    scale
}
