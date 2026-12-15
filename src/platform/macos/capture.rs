use super::{DesktopUnits, WindowBounds};

#[path = "windows.rs"]
mod windows;
pub(super) use windows::visible;

pub const DESKTOP_UNITS: DesktopUnits = DesktopUnits::Points;
pub(super) const PARALLEL_DISPLAYS: bool = true;

pub fn capture_permission() -> bool {
    objc2_core_graphics::CGPreflightScreenCaptureAccess()
}

pub(super) fn units(_: f32) -> f32 {
    1.0
}
