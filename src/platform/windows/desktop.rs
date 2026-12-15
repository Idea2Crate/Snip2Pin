use super::{egui, pin_window};
use snip2pin::i18n::Message;

pub(crate) const PIN_MAXIMIZE_BUTTON: Option<bool> = Some(false);

pub(super) const CJK_FONTS: &[&str] = &["C:\\Windows\\Fonts\\msyh.ttc"];

#[allow(unsafe_code)]
pub fn pointer_position() -> Option<[f32; 2]> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetPhysicalCursorPos};
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: A valid, writable POINT stays alive for this synchronous API call.
    (unsafe { GetPhysicalCursorPos(&mut point) } != 0).then_some([point.x as f32, point.y as f32])
}

pub fn global_shortcuts_supported() -> bool {
    true
}

pub fn finish_capture(ctx: &egui::Context) {
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
}

/// Reveal prepared passive Windows layers without changing geometry or focus.
pub fn reveal_screen_layers() -> Result<(), Message> {
    pin_window::selection_opacity(u8::MAX)
}

/// Conceal existing passive Windows layers before changing their bounds.
pub fn conceal_screen_layers() -> Result<(), Message> {
    pin_window::selection_opacity(0)
}
