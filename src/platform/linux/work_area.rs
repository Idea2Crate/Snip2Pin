use super::{Display, Rect, on_displays};
use crate::platform::x11::existing_atom;
use eframe::egui::{Pos2, Vec2};

pub(crate) fn read_many(displays: &[Display]) -> Vec<Option<Rect>> {
    on_displays(displays, desktop_area())
}

fn desktop_area() -> Option<Rect> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{AtomEnum, ConnectionExt},
    };
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let desktop = connection
        .get_property(
            false,
            root,
            existing_atom(&connection, b"_NET_CURRENT_DESKTOP").ok()?,
            AtomEnum::CARDINAL,
            0,
            1,
        )
        .ok()?
        .reply()
        .ok()?
        .value32()?
        .next()?;
    let offset = desktop.checked_mul(4)?;
    let work = connection
        .get_property(
            false,
            root,
            existing_atom(&connection, b"_NET_WORKAREA").ok()?,
            AtomEnum::CARDINAL,
            offset,
            4,
        )
        .ok()?
        .reply()
        .ok()?;
    let mut values = work.value32()?;
    let origin = Pos2::new(values.next()? as i32 as f32, values.next()? as i32 as f32);
    let size = Vec2::new(values.next()? as f32, values.next()? as f32);
    Some(Rect::from_min_size(origin, size))
}
