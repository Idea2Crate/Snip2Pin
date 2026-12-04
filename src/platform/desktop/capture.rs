use eframe::egui::{ColorImage, Rect};
use image::RgbaImage;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use xcap::Monitor;

use super::{CaptureSurface, WindowBounds};
use crate::i18n::{Message, Text};
use crate::pin::DesktopUnits;

#[cfg(target_os = "linux")]
#[path = "../linux/windows.rs"]
mod windows;
#[cfg(target_os = "macos")]
#[path = "../macos/windows.rs"]
mod windows;
#[cfg(target_os = "windows")]
#[path = "../windows/windows.rs"]
mod windows;

/// Coordinate domain reported by the native capture and window backends.
pub const DESKTOP_UNITS: DesktopUnits = if cfg!(target_os = "macos") {
    DesktopUnits::Points
} else {
    DesktopUnits::Pixels
};

#[derive(Clone, Debug)]
pub struct Display {
    pub id: u32,
    /// Desktop origin in native points on macOS, physical pixels elsewhere.
    pub origin: [f32; 2],
    pub size: [f32; 2],
    pub scale: f32,
}

pub struct Snapshot {
    pub display: Display,
    pub pixels: Arc<ColorImage>,
    pub windows: Arc<[WindowBounds]>,
}

impl Snapshot {
    /// Convert on the capture worker. Selection and GPU upload share this allocation.
    pub fn from_rgba(display: Display, pixels: RgbaImage) -> Self {
        let size = [pixels.width() as usize, pixels.height() as usize];
        Self {
            display,
            pixels: Arc::new(ColorImage::from_rgba_unmultiplied(size, pixels.as_raw())),
            windows: Arc::from([]),
        }
    }
    pub fn pixel_size(&self) -> [u32; 2] {
        self.pixels.resolution().map(|length| length as u32)
    }
}

impl Display {
    pub fn capture_surface(&self, pixel_step: [u32; 2]) -> CaptureSurface {
        CaptureSurface::native(
            WindowBounds {
                origin: self.origin.map(f64::from),
                size: self.size.map(f64::from),
            },
            DESKTOP_UNITS.per_point(self.scale),
            pixel_step,
        )
    }

    pub fn contains(&self, point: [f32; 2]) -> bool {
        (0..2).all(|axis| {
            point[axis] >= self.origin[axis] && point[axis] < self.origin[axis] + self.size[axis]
        })
    }

    pub fn position(&self) -> [f32; 2] {
        self.origin
            .map(|value| value / DESKTOP_UNITS.per_point(self.scale))
    }

    pub fn logical_size(&self) -> [f32; 2] {
        self.size
            .map(|value| value / DESKTOP_UNITS.per_point(self.scale))
    }

    pub fn logical_bounds(&self) -> Rect {
        Rect::from_min_size(self.position().into(), self.logical_size().into())
    }

    pub fn desktop_bounds(&self) -> Rect {
        Rect::from_min_size(self.origin.into(), self.size.into())
    }
}

fn describe(monitor: &Monitor) -> Result<Display, Message> {
    let result = || -> xcap::XCapResult<Display> {
        Ok(from_backend(
            monitor.id()?,
            [monitor.x()? as f32, monitor.y()? as f32],
            [monitor.width()? as f32, monitor.height()? as f32],
            monitor.scale_factor()?,
        ))
    };
    result().map_err(|error| error.to_string().into())
}

fn from_backend(id: u32, origin: [f32; 2], size: [f32; 2], scale: f32) -> Display {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    Display {
        id,
        origin: origin.map(|value| value * backend_units(scale)),
        size: size.map(|value| value * backend_units(scale)),
        scale,
    }
}

pub fn displays() -> Result<Vec<Display>, Message> {
    let monitors = Monitor::all().map_err(|error| error.to_string())?;
    monitors
        .into_iter()
        .map(|monitor| describe(&monitor))
        .collect()
}

pub fn desktop(cancelled: &AtomicBool) -> Result<Vec<Snapshot>, Message> {
    #[cfg(target_os = "macos")]
    if !objc2_core_graphics::CGPreflightScreenCaptureAccess() {
        // The UI owns authorization. A worker must never present a permission
        // dialog or capture while access is absent/revoked.
        return Err(Text::NoCaptureAccess.into());
    }
    let monitors = Monitor::all().map_err(|error| error.to_string())?;
    if monitors.is_empty() {
        return Err(Text::NoDisplays.into());
    }
    let displays = monitors
        .iter()
        .map(describe)
        .collect::<Result<Vec<_>, _>>()?;
    if cancelled.load(Ordering::Acquire) {
        return Err(Text::CaptureCanceled.into());
    }
    let windows: Arc<[WindowBounds]> = windows::visible(cancelled).into();
    if let ([monitor], [display]) = (monitors.as_slice(), displays.as_slice()) {
        return capture_monitor(monitor, display.clone(), cancelled).map(|mut snapshot| {
            snapshot.windows = windows;
            vec![snapshot]
        });
    }
    // Portal capture on Linux is coordinated by the desktop; do not request
    // concurrent permission dialogs. Windows/macOS capture independent displays.
    let mut snapshots = collect_displays(
        displays,
        !cfg!(target_os = "linux"),
        |display| {
            let monitor = Monitor::all()
                .map_err(|error| error.to_string())?
                .into_iter()
                .find(|monitor| monitor.id().ok() == Some(display.id))
                .ok_or(Text::DisplayDisconnected)?;
            capture_monitor(&monitor, display, cancelled)
        },
        cancelled,
    )?;
    for snapshot in &mut snapshots {
        snapshot.windows = windows.clone();
    }
    Ok(snapshots)
}

fn capture_monitor(
    monitor: &Monitor,
    display: Display,
    cancelled: &AtomicBool,
) -> Result<Snapshot, Message> {
    if cancelled.load(Ordering::Acquire) {
        return Err(Text::CaptureCanceled.into());
    }
    let pixels = monitor
        .capture_image()
        .map_err(|error| Text::CaptureFailed.with(error))?;
    if pixels.width() == 0 || pixels.height() == 0 {
        return Err(Text::EmptyCapture.into());
    }
    Ok(Snapshot::from_rgba(display, pixels))
}

/// xcap's X11 descriptor divides XRandR coordinates by Xft scale, whereas our
/// non-macOS native domain (including the X11 pointer) uses physical pixels.
fn backend_units(scale: f32) -> f32 {
    if cfg!(target_os = "linux") {
        scale
    } else {
        1.0
    }
}

fn collect_displays(
    displays: Vec<Display>,
    parallel: bool,
    capture: impl Fn(Display) -> Result<Snapshot, Message> + Sync,
    cancelled: &AtomicBool,
) -> Result<Vec<Snapshot>, Message> {
    let capture = |display| {
        if cancelled.load(Ordering::Acquire) {
            Err(Text::CaptureCanceled.into())
        } else {
            capture(display)
        }
    };
    if !parallel || displays.len() < 2 {
        return displays.into_iter().map(capture).collect();
    }
    std::thread::scope(|scope| {
        let jobs: Vec<_> = displays
            .into_iter()
            .map(|display| {
                let capture = &capture;
                scope.spawn(move || capture(display))
            })
            .collect();
        jobs.into_iter()
            .map(|job| {
                job.join()
                    .map_err(|_| Message::from(Text::CaptureCrashed))?
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    #[test]
    fn backend_descriptors_use_one_native_domain_and_validate_scale_first() {
        let display = from_backend(1, [-1920.0, 40.0], [1920.0, 1080.0], 2.0);
        let units = if cfg!(target_os = "linux") { 2.0 } else { 1.0 };
        assert_eq!(display.origin, [-1920.0 * units, 40.0 * units]);
        assert_eq!(display.size, [1920.0 * units, 1080.0 * units]);
        if cfg!(target_os = "linux") {
            assert_eq!(display.position(), [-1920.0, 40.0]);
            assert_eq!(display.logical_size(), [1920.0, 1080.0]);
            assert!(display.contains([-3800.0, 100.0]));
        }
        for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let display = from_backend(1, [-100.0, 20.0], [200.0, 100.0], scale);
            assert_eq!(display.scale, 1.0);
            assert_eq!(display.origin, [-100.0, 20.0]);
            assert_eq!(display.size, [200.0, 100.0]);
        }
    }

    #[test]
    fn independent_displays_start_together_and_keep_topology_order() {
        let (entered, started) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let capture = std::thread::spawn(move || {
            let wait = Mutex::new(wait);
            let first = from_backend(0, [0.0, 0.0], [100.0, 100.0], 1.0);
            let mut second = first.clone();
            second.id = 1;
            collect_displays(
                vec![first, second],
                true,
                |display| {
                    entered.send(display.id).expect("entered");
                    wait.lock().expect("wait").recv().expect("release");
                    Ok(Snapshot {
                        display,
                        windows: Arc::from([]),
                        pixels: Arc::new(ColorImage::filled([1, 1], eframe::egui::Color32::BLACK)),
                    })
                },
                &AtomicBool::new(false),
            )
        });
        let first = started.recv_timeout(Duration::from_secs(5));
        let second = started.recv_timeout(Duration::from_secs(5));
        release.send(()).expect("release");
        release.send(()).expect("release");
        assert!(
            first.is_ok() && second.is_ok(),
            "both backends must enter before either finishes"
        );
        let frames = capture.join().expect("capture thread").expect("frames");
        assert_eq!(
            frames
                .iter()
                .map(|frame| frame.display.id)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
    }

    #[test]
    fn cancelling_a_serial_backend_stops_before_the_next_display() {
        let cancelled = AtomicBool::new(false);
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let display = from_backend(0, [0.0, 0.0], [100.0, 100.0], 1.0);
        let result = collect_displays(
            vec![display.clone(), display],
            false,
            |display| {
                calls.fetch_add(1, Ordering::Relaxed);
                cancelled.store(true, Ordering::Release);
                Ok(Snapshot {
                    display,
                    windows: Arc::from([]),
                    pixels: Arc::new(ColorImage::filled([1, 1], eframe::egui::Color32::BLACK)),
                })
            },
            &cancelled,
        );
        assert!(result.is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
}
