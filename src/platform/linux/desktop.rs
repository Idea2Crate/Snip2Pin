use super::egui;

pub(crate) mod x11;

pub(crate) const PIN_MAXIMIZE_BUTTON: Option<bool> = None;

pub(super) const CJK_FONTS: &[&str] = &[
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
];

pub fn pointer_position() -> Option<[f32; 2]> {
    use x11rb::{connection::Connection, protocol::xproto::ConnectionExt};
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let pointer = connection.query_pointer(root).ok()?.reply().ok()?;
    pointer
        .same_screen
        .then_some([f32::from(pointer.root_x), f32::from(pointer.root_y)])
}

pub fn global_shortcuts_supported() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none()
}

pub fn finish_capture(_: &egui::Context) {
    // Hiding the Linux selection layer lets the WM restore the previous focus.
    // Activating Home here can instead produce a GNOME "window is ready" notice
    // when focus-stealing prevention rejects that unsolicited activation.
}
