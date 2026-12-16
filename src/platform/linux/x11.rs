//! X11 property lookup shared by capture and native windows.
use snip2pin::i18n::Message;
use x11rb::{
    connection::Connection,
    protocol::xproto::{Atom, ConnectionExt},
};

/// Query without creating atoms. Zero means the window manager has not registered the name.
pub(crate) fn existing_atom(connection: &impl Connection, name: &[u8]) -> Result<Atom, Message> {
    Ok(connection
        .intern_atom(true, name)
        .map_err(|error| error.to_string())?
        .reply()
        .map_err(|error| error.to_string())?
        .atom)
}
