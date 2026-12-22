use super::{Activation, focus_owned_by, title};
use crate::app::pins::pin_id;
use crate::platform::{property_value, x11::existing_atom};
use eframe::egui::{Context, ViewportCommand};
use snip2pin::i18n::{Message, Text};

/// Event-triggered focus queries reuse an X11 connection for the menu's lifetime.
#[derive(Default)]
pub struct AppFocus {
    x11: Option<(x11rb::rust_connection::RustConnection, u32)>,
}

impl AppFocus {
    pub fn current(&mut self) -> Option<bool> {
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
        std::env::var_os("DISPLAY")?;
        if self.x11.is_none() {
            let (connection, _) = x11rb::connect(None).ok()?;
            let pid = existing_atom(&connection, b"_NET_WM_PID").ok()?;
            if pid == 0 {
                return None;
            }
            self.x11 = Some((connection, pid));
        }
        let (connection, pid) = self.x11.as_ref()?;
        let focus = connection.get_input_focus().ok()?.reply().ok()?.focus;
        focus_owned_by(focus, std::process::id(), |window| {
            let property = connection
                .get_property(false, window, *pid, AtomEnum::CARDINAL, 0, 1)
                .ok()?
                .reply()
                .ok()?;
            if property.format == 32 && property.bytes_after == 0 {
                return Some((Some(property.value32()?.next()?), 0));
            }
            if property.format != 0 {
                return None;
            }
            let tree = connection.query_tree(window).ok()?.reply().ok()?;
            if tree.parent == tree.root && crate::platform::uses_xwayland() {
                // When focus leaves XWayland, Mutter can focus its own window
                // without _NET_WM_PID. Ask the server who owns that window.
                return Some((local_client_pid(connection, window), 0));
            }
            Some((None, tree.parent))
        })
    }
}

fn local_client_pid(connection: &impl x11rb::connection::Connection, window: u32) -> Option<u32> {
    use x11rb::protocol::res::{self, ClientIdMask, ClientIdSpec};

    let version = res::query_version(connection, 1, 2).ok()?.reply().ok()?;
    if (version.server_major, version.server_minor) < (1, 2) {
        return None;
    }
    let spec = ClientIdSpec {
        client: window,
        mask: ClientIdMask::LOCAL_CLIENT_PID,
    };
    let reply = res::query_client_ids(connection, &[spec])
        .ok()?
        .reply()
        .ok()?;
    match reply.ids.as_slice() {
        [id] if id.spec.mask == spec.mask => id.value.first().copied(),
        _ => None,
    }
}

pub fn activate(ctx: &Context, id: u64, activation: Activation) -> Result<(), Message> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{
            AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, EventMask, StackMode,
        },
    };

    // A new pin can draw before the WM adds it to _NET_CLIENT_LIST.
    // Ask the owning viewport directly. Only Locate needs sibling stacking.
    if activation == Activation::Paste {
        ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::Focus);
        return Ok(());
    }

    // The app chooses X11 whenever DISPLAY exists. Native Wayland provides no
    // equivalent request through this backend; native focus remains authoritative.
    if std::env::var_os("DISPLAY").is_none() {
        return Ok(());
    }
    let (connection, screen) = x11rb::connect(None).map_err(|error| error.to_string())?;
    let root = connection.setup().roots[screen].root;
    let pid = existing_atom(&connection, b"_NET_WM_PID")?;
    if pid == 0 {
        return Err(Text::PinNotFound.into());
    }
    let windows = named_x11_windows(&connection, root, &title(id))?;
    let active = existing_atom(&connection, b"_NET_ACTIVE_WINDOW")?;
    let supported_atom = existing_atom(&connection, b"_NET_SUPPORTED")?;
    if supported_atom == 0 {
        return Ok(());
    }
    let supported = connection
        .get_property(false, root, supported_atom, AtomEnum::ATOM, 0, u32::MAX)
        .map_err(|error| error.to_string())?
        .reply()
        .map_err(|error| error.to_string())?;
    let supports = |atom| {
        atom != 0
            && supported
                .value32()
                .is_some_and(|mut values| values.any(|value| value == atom))
    };
    if !supports(active) {
        return Ok(());
    }
    let sibling = property_value(&connection, root, active, AtomEnum::WINDOW).filter(|window| {
        property_value(&connection, *window, pid, AtomEnum::CARDINAL) == Some(std::process::id())
    });
    if let Some(window) = windows.into_iter().next() {
        let sibling = sibling.filter(|sibling| *sibling != window);
        let restack = existing_atom(&connection, b"_NET_RESTACK_WINDOW")?;
        if sibling.is_some() && !supports(restack) {
            // Do not cover the initiating list when its WM cannot keep it above us.
            return Ok(());
        }
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        connection
            .send_event(
                false,
                root,
                mask,
                ClientMessageEvent::new(
                    32,
                    window,
                    active,
                    [1, x11rb::CURRENT_TIME, sibling.unwrap_or(0), 0, 0],
                ),
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        // The WM decides activation and stacking. Send each request once, in
        // order, without polling or trying to override its focus policy.
        if let Some(sibling) = sibling {
            // Reparenting window managers make the client windows non-siblings.
            // Ask the WM to restack them instead of a failing ConfigureWindow.
            let event = ClientMessageEvent::new(
                32,
                window,
                restack,
                [1, sibling, u32::from(StackMode::BELOW), 0, 0],
            );
            connection.send_event(false, root, mask, event)
        } else {
            connection.configure_window(
                window,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )
        }
        .map_err(|error| error.to_string())?
        .check()
        .map_err(|error| error.to_string())?;
        connection.flush().map_err(|error| error.to_string())?;
        return Ok(());
    }
    Err(Text::PinNotFound.into())
}

pub(crate) fn named_x11_windows(
    connection: &impl x11rb::connection::Connection,
    root: u32,
    title: &str,
) -> Result<Vec<u32>, Message> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    let clients = existing_atom(connection, b"_NET_CLIENT_LIST")?;
    let pid = existing_atom(connection, b"_NET_WM_PID")?;
    let name = existing_atom(connection, b"_NET_WM_NAME")?;
    let utf8 = existing_atom(connection, b"UTF8_STRING")?;
    if [clients, pid, name, utf8].contains(&0) {
        return Err(Text::PinNotFound.into());
    }
    let list = connection
        .get_property(false, root, clients, AtomEnum::WINDOW, 0, u32::MAX)
        .map_err(|error| error.to_string())?
        .reply()
        .map_err(|error| error.to_string())?;
    let mut windows = Vec::new();
    for window in list.value32().into_iter().flatten() {
        if property_value(connection, window, pid, AtomEnum::CARDINAL) != Some(std::process::id()) {
            continue;
        }
        let named = connection
            .get_property(false, window, name, utf8, 0, title.len().div_ceil(4) as u32)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|reply| {
                reply.format == 8 && reply.bytes_after == 0 && reply.value == title.as_bytes()
            });
        if named {
            windows.push(window);
        }
    }
    Ok(windows)
}

pub(crate) fn raise_selection() -> Result<(), Message> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{ConfigureWindowAux, ConnectionExt, StackMode},
    };
    if std::env::var_os("DISPLAY").is_none() {
        return Ok(());
    }
    let (connection, screen) = x11rb::connect(None).map_err(|error| error.to_string())?;
    let root = connection.setup().roots[screen].root;
    for window in named_x11_windows(&connection, root, snip2pin::SELECTION_WINDOW_TITLE)? {
        connection
            .configure_window(
                window,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
    }
    connection.flush().map_err(|error| error.to_string())?;
    Ok(())
}
