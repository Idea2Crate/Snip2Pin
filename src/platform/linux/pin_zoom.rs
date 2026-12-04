use super::super::pin_window;
use snip2pin::{capture::DESKTOP_UNITS, i18n::Message, pin::Zoom};

pub(super) struct Window {
    connection: x11rb::rust_connection::RustConnection,
    root: u32,
    window: u32,
    extents: u32,
}

impl Window {
    pub fn find(id: u64) -> Result<Option<Self>, Message> {
        use x11rb::{connection::Connection, protocol::xproto::ConnectionExt};
        if std::env::var_os("DISPLAY").is_none() {
            return Ok(None);
        }
        let (connection, screen) = x11rb::connect(None).map_err(|error| error.to_string())?;
        let root = connection.setup().roots[screen].root;
        let window = pin_window::named_x11_windows(&connection, root, &pin_window::title(id))?
            .into_iter()
            .next()
            .ok_or(snip2pin::i18n::Text::PinNotFound)?;
        let extents = connection
            .intern_atom(true, b"_NET_FRAME_EXTENTS")
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?
            .atom;
        Ok(Some(Self {
            connection,
            root,
            window,
            extents,
        }))
    }
    pub fn apply(
        &self,
        pixels: [usize; 2],
        scale: f32,
        commands: &[Zoom],
        _editing: bool,
    ) -> Result<(), Message> {
        use eframe::egui::{Rect, pos2, vec2};
        use x11rb::{
            connection::Connection,
            protocol::xproto::{AtomEnum, ConfigureWindowAux, ConnectionExt},
        };
        let connection = &self.connection;
        let root = self.root;
        let window = self.window;
        let geometry = connection
            .get_geometry(window)
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?;
        let origin = connection
            .translate_coordinates(window, root, 0, 0)
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?;
        let current = Rect::from_min_size(
            pos2(f32::from(origin.dst_x), f32::from(origin.dst_y)) / scale,
            vec2(f32::from(geometry.width), f32::from(geometry.height)) / scale,
        );
        let Some(target) =
            snip2pin::pin::zoom_rect(current, pixels, DESKTOP_UNITS.window_scale(scale), commands)
        else {
            return Ok(());
        };
        let atom = self.extents;
        // Undecorated clients normally have zero extents; honor the WM if present.
        let extents = if atom != 0 {
            connection
                .get_property(false, window, atom, AtomEnum::CARDINAL, 0, 4)
                .map_err(|error| error.to_string())?
                .reply()
                .map_err(|error| error.to_string())?
                .value32()
                .map(|values| values.collect::<Vec<_>>())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let inset = if extents.len() == 4 {
            vec2(extents[0] as f32, extents[2] as f32)
        } else {
            eframe::egui::Vec2::ZERO
        };
        let position = target.min.to_vec2() * scale - inset;
        let size = target.size() * scale;
        connection
            .configure_window(
                window,
                &ConfigureWindowAux::new()
                    .x(position.x.round() as i32)
                    .y(position.y.round() as i32)
                    .width(size.x.round() as u32)
                    .height(size.y.round() as u32),
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        connection.flush().map_err(|error| error.to_string())?;
        Ok(())
    }
}
