use super::egui;

pub(crate) const RETAIN_IDLE: bool = false;

// A slow X11 display can delay another display's redraw. eframe's fallback
// drains deferred viewport input without delivering it (egui#9297). Immediate
// viewports keep the mouse events until the root actually paints the selection.
pub(crate) const GROUP_MULTI_DISPLAY_CAPTURE: bool = true;

pub(crate) fn can_focus(ui: &egui::Ui) -> bool {
    // winit ignores Focus until X11 maps the window. Entering the mapped
    // layer delivers a pointer position even when the mouse hasn't moved.
    ui.input(|input| input.pointer.has_pointer())
}

pub(crate) fn probe_focus() {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask};
    let Ok((connection, screen)) = x11rb::connect(None) else {
        return;
    };
    let root = connection.setup().roots[screen].root;
    let Ok(windows) = crate::platform::pin_window::named_x11_windows(
        &connection,
        root,
        snip2pin::SELECTION_WINDOW_TITLE,
    ) else {
        return;
    };
    let Ok(pointer) = connection.query_pointer(root) else {
        return;
    };
    let Ok(pointer) = pointer.reply() else { return };
    if !windows.contains(&pointer.child) {
        eprintln!("[focus-qa] selection not mapped under cursor");
        return;
    }
    let Ok(atom) = crate::platform::x11::existing_atom(&connection, b"_NET_ACTIVE_WINDOW") else {
        return;
    };
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    let event = ClientMessageEvent::new(32, pointer.child, atom, [1, 0, 0, 0, 0]);
    let _ = connection.send_event(false, root, mask, event);
    let _ = connection.flush();
    eprintln!("[focus-qa] native request");
}
