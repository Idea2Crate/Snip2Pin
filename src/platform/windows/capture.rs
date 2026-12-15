use super::{DesktopUnits, WindowBounds};

#[path = "windows.rs"]
mod windows;
pub(super) use windows::visible;

pub const DESKTOP_UNITS: DesktopUnits = DesktopUnits::Pixels;
pub(super) const PARALLEL_DISPLAYS: bool = true;

pub fn capture_permission() -> bool {
    true
}

pub(super) fn units(_: f32) -> f32 {
    1.0
}
