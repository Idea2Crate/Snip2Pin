use std::sync::Arc;

use eframe::egui::{Color32, ColorImage};
use snip2pin::{
    capture::{Display, Snapshot, WindowBounds},
    geometry::PixelRect,
};

pub(super) fn display() -> Display {
    Display {
        id: 0,
        origin: [80.0, 100.0],
        size: [680.0, 420.0],
        scale: 1.0,
    }
}

/// Generated pixels for native tests.
pub(super) fn snapshot() -> Snapshot {
    const PIXELS: [u32; 2] = [960, 600];
    const CELL_SIZE: u32 = 80;
    const COLORS: [Color32; 2] = [
        Color32::from_rgb(70, 132, 110),
        Color32::from_rgb(225, 238, 228),
    ];
    Snapshot {
        display: display(),
        windows: Arc::from([]),
        pixels: Arc::new(ColorImage::new(
            PIXELS.map(|size| size as usize),
            (0..PIXELS[1])
                .flat_map(|y| {
                    (0..PIXELS[0]).map(move |x| {
                        COLORS[((x / CELL_SIZE + y / CELL_SIZE) % COLORS.len() as u32) as usize]
                    })
                })
                .collect(),
        )),
    }
}

/// Generated window scene for native capture tests.
pub(super) fn windows() -> Snapshot {
    let mut snapshot = snapshot();
    let rectangles = [
        PixelRect {
            x: 260,
            y: 160,
            width: 520,
            height: 340,
        },
        PixelRect {
            x: 80,
            y: 80,
            width: 420,
            height: 320,
        },
    ];
    let image = Arc::make_mut(&mut snapshot.pixels);
    for (index, rect) in rectangles.iter().enumerate().rev() {
        for y in rect.y..rect.y + rect.height {
            for x in rect.x..rect.x + rect.width {
                let border = x == rect.x
                    || x == rect.x + rect.width - 1
                    || y == rect.y
                    || y == rect.y + rect.height - 1;
                image[(x as usize, y as usize)] = if border {
                    Color32::from_gray(32)
                } else if y < rect.y + 28 {
                    Color32::from_rgb(48, 66 + index as u8 * 30, 90)
                } else {
                    let color = image[(x as usize, y as usize)];
                    Color32::from_rgb(color.r() / 3 * 2, color.g() / 3 * 2, color.b() / 3 * 2)
                };
            }
        }
    }
    let units: [f64; 2] = std::array::from_fn(|axis| {
        f64::from(snapshot.display.size[axis]) / f64::from(snapshot.pixel_size()[axis])
    });
    snapshot.windows = rectangles
        .map(|rect| WindowBounds {
            origin: [
                f64::from(snapshot.display.origin[0]) + f64::from(rect.x) * units[0],
                f64::from(snapshot.display.origin[1]) + f64::from(rect.y) * units[1],
            ],
            size: [
                f64::from(rect.width) * units[0],
                f64::from(rect.height) * units[1],
            ],
        })
        .into();
    snapshot
}
