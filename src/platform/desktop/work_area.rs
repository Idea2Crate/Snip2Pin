//! Keep the usable rectangle in physical desktop coordinates.
use eframe::egui::Rect;
use snip2pin::capture::Display;

fn on_display(display: &Display, area: Rect) -> Option<Rect> {
    let usable = display.desktop_bounds().intersect(area);
    usable.is_positive().then_some(usable)
}

#[cfg(target_os = "windows")]
#[path = "../windows/work_area.rs"]
mod backend;
#[cfg(target_os = "linux")]
#[path = "../linux/work_area.rs"]
mod backend;

#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(super) use backend::read_many;

#[cfg(any(target_os = "linux", test))]
fn on_displays(displays: &[Display], area: Option<Rect>) -> Vec<Option<Rect>> {
    displays
        .iter()
        .map(|display| area.and_then(|area| on_display(display, area)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, Vec2};

    #[test]
    fn usable_area_stays_in_desktop_pixels_at_high_dpi() {
        let display = Display {
            id: 1,
            origin: [-3840.0, 0.0],
            size: [3840.0, 2160.0],
            scale: 2.0,
        };
        let area = Rect::from_min_max(Pos2::new(-3840.0, 60.0), Pos2::new(3840.0, 2080.0));
        assert_eq!(
            on_display(&display, area),
            Some(Rect::from_min_max(
                Pos2::new(-3840.0, 60.0),
                Pos2::new(0.0, 2080.0)
            ))
        );
        assert!(
            on_display(
                &display,
                Rect::from_min_size(Pos2::new(100.0, 0.0), Vec2::splat(100.0))
            )
            .is_none()
        );
    }

    #[test]
    fn shared_work_area_preserves_display_order_and_missing_intersections() {
        let displays = [
            Display {
                id: 2,
                origin: [0.0, -900.0],
                size: [1600.0, 900.0],
                scale: 1.0,
            },
            Display {
                id: 1,
                origin: [-1280.0, 0.0],
                size: [1280.0, 1024.0],
                scale: 2.0,
            },
            Display {
                id: 3,
                origin: [3000.0, 0.0],
                size: [100.0, 100.0],
                scale: 1.0,
            },
        ];
        let area = Rect::from_min_max(Pos2::new(-1280.0, -880.0), Pos2::new(1600.0, 1000.0));
        let areas = on_displays(&displays, Some(area));
        assert_eq!(
            areas,
            vec![
                Some(Rect::from_min_max(
                    Pos2::new(0.0, -880.0),
                    Pos2::new(1600.0, 0.0)
                )),
                Some(Rect::from_min_max(
                    Pos2::new(-1280.0, 0.0),
                    Pos2::new(0.0, 1000.0)
                )),
                None,
            ]
        );
        assert_eq!(on_displays(&displays, None), vec![None; 3]);
    }
}
