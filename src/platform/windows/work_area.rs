use super::{Display, Rect, on_display};
use eframe::egui::{Pos2, Vec2};

pub(crate) fn read_many(displays: &[Display]) -> Vec<Option<Rect>> {
    displays.iter().map(read).collect()
}

#[allow(unsafe_code)]
fn read(display: &Display) -> Option<Rect> {
    use windows_sys::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    };
    let center = Pos2::from(display.origin) + Vec2::from(display.size) / 2.0;
    let empty = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        rcMonitor: empty,
        rcWork: empty,
        dwFlags: 0,
    };
    // SAFETY: POINT is passed by value. info is writable, correctly sized and
    // lives throughout the call; no monitor handle or borrowed pointer escapes.
    let valid = unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: center.x as i32,
                y: center.y as i32,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0
    };
    valid
        .then(|| {
            on_display(
                display,
                Rect::from_min_max(
                    Pos2::new(info.rcWork.left as f32, info.rcWork.top as f32),
                    Pos2::new(info.rcWork.right as f32, info.rcWork.bottom as f32),
                ),
            )
        })
        .flatten()
}
