use super::egui;
use snip2pin::i18n::{Message, Text};
use x11rb::{
    connection::Connection,
    protocol::xproto::{Atom, AtomEnum, ConnectionExt, Window},
};

pub(crate) mod x11;

pub(crate) const PIN_MAXIMIZE_BUTTON: Option<bool> = None;

pub(super) const CJK_FONTS: &[&str] = &[
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
];

pub fn pointer_position() -> Option<[f32; 2]> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let pointer = connection.query_pointer(root).ok()?.reply().ok()?;
    pointer
        .same_screen
        .then_some([f32::from(pointer.root_x), f32::from(pointer.root_y)])
}

pub fn global_shortcuts_supported() -> bool {
    !x11::wayland_session()
}

/// Only consider clients from this process, even if another app uses the same role.
pub(crate) fn app_windows(
    connection: &impl Connection,
    root: Window,
) -> Result<Vec<Window>, Message> {
    let clients = x11::existing_atom(connection, b"_NET_CLIENT_LIST")?;
    let pid = x11::existing_atom(connection, b"_NET_WM_PID")?;
    if clients == 0 || pid == 0 {
        return Err(Text::PinNotFound.into());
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

pub fn finish_capture(_: &egui::Context) {
    // Hiding the Linux selection layer lets the WM restore the previous focus.
    // Activating Home here can instead produce a GNOME "window is ready" notice
    // when focus-stealing prevention rejects that unsolicited activation.
}
