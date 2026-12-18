//! Session and property lookup shared by capture and native windows.
use snip2pin::i18n::Message;
use x11rb::{
    connection::Connection,
    protocol::xproto::{Atom, AtomEnum, ConnectionExt, Window},
};

pub(crate) fn wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|session| session == "wayland")
}

/// Query without creating atoms. Zero means the window manager has not registered the name.
pub(crate) fn existing_atom(connection: &impl Connection, name: &[u8]) -> Result<Atom, Message> {
    Ok(connection
        .intern_atom(true, name)
        .map_err(|error| error.to_string())?
        .reply()
        .map_err(|error| error.to_string())?
        .atom)
}

/// Only consider clients from this process, even if another app uses the same role.
pub(crate) fn app_windows(
    connection: &impl Connection,
    root: Window,
) -> Result<Vec<Window>, Message> {
    let clients = existing_atom(connection, b"_NET_CLIENT_LIST")?;
    let pid = existing_atom(connection, b"_NET_WM_PID")?;
    if clients == 0 || pid == 0 {
        return Ok(Vec::new());
    }
    let list = connection
        .get_property(false, root, clients, AtomEnum::WINDOW, 0, u32::MAX)
        .map_err(|error| error.to_string())?
        .reply()
        .map_err(|error| error.to_string())?;
    Ok(list
        .value32()
        .into_iter()
        .flatten()
        .filter(|&window| {
            property_value(connection, window, pid, AtomEnum::CARDINAL) == Some(std::process::id())
        })
        .collect())
}

pub(crate) fn property_value(
    connection: &impl Connection,
    window: Window,
    property: Atom,
    kind: AtomEnum,
) -> Option<u32> {
    connection
        .get_property(false, window, property, kind, 0, 1)
        .ok()?
        .reply()
        .ok()?
        .value32()?
        .next()
}
