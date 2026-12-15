use super::{Display, Rect, on_displays};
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
    let atom = |name: &[u8]| {
        connection
            .intern_atom(true, name)
            .ok()?
            .reply()
            .ok()
            .map(|reply| reply.atom)
    };
    let desktop = connection
        .get_property(
            false,
            root,
            atom(b"_NET_CURRENT_DESKTOP")?,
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
            atom(b"_NET_WORKAREA")?,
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
