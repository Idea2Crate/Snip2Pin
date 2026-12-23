use super::egui;
use std::sync::LazyLock;
use x11rb::{
    connection::Connection,
    protocol::xproto::{Atom, AtomEnum, ConnectionExt, KeyButMask, QueryPointerReply, Window},
};

pub(crate) mod x11;

pub(crate) const PIN_MAXIMIZE_BUTTON: Option<bool> = None;

pub(super) const CJK_FONTS: &[&str] = &[
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
];

fn pointer() -> Option<QueryPointerReply> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    connection.query_pointer(root).ok()?.reply().ok()
}

pub fn pointer_position() -> Option<[f32; 2]> {
    let pointer = pointer()?;
    pointer
        .same_screen
        .then_some([f32::from(pointer.root_x), f32::from(pointer.root_y)])
}

pub fn global_shortcuts_supported() -> bool {
    !x11::wayland_session()
}

pub(crate) fn uses_xwayland() -> bool {
    static XWAYLAND: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("DISPLAY").is_some() && x11::wayland_session());
    *XWAYLAND
}

pub(crate) fn paste_focus_ready(ui: &egui::Ui) -> bool {
    // X11 can draw before mapping. winit ignores focus requests until the first
    // VisibilityNotify, which eframe exposes as an initial occlusion state.
    ui.input(|i| i.viewport().occluded.is_some()) || (x11::wayland_session() && !uses_xwayland())
}

pub(crate) fn show_pin(
    ctx: &egui::Context,
    id: egui::ViewportId,
    builder: egui::ViewportBuilder,
    paint: impl Fn(&mut egui::Ui) + Send + Sync + 'static,
) {
    // Register the window first. A late deferred redraw can consume a press
    // without running the pin UI, so paint XWayland pins with their parent.
    if uses_xwayland() && ctx.input(|i| i.raw.viewports.contains_key(&id)) {
        ctx.show_viewport_immediate(id, builder, |ui, _| {
            ui.input_mut(|input| sync_pin_press(input, pointer));
            paint(ui);
        });
    } else {
        ctx.show_viewport_deferred(id, builder, move |ui, _| paint(ui));
    }
}

fn sync_pin_press(input: &mut egui::InputState, query: impl FnOnce() -> Option<QueryPointerReply>) {
    // An activating click can precede winit's modifier update. Only fill
    // in a missing Alt while the key and the primary button are still down.
    if !input.pointer.primary_pressed()
        || !input.pointer.primary_down()
        || (input.focused && !input.events.contains(&egui::Event::WindowFocused(true)))
    {
        return;
    }
    for event in input.events.iter_mut().rev() {
        if let egui::Event::PointerButton {
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers,
            ..
        } = event
        {
            if !modifiers.alt {
                modifiers.alt = query()
                    .is_some_and(|p| p.mask.contains(KeyButMask::MOD1 | KeyButMask::BUTTON1));
            }
            break;
        }
    }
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

#[test]
fn only_an_activating_press_can_recover_a_held_alt() {
    use egui::{Event, Modifiers, PointerButton};
    let press = |activating: bool, mask| {
        let mut input = egui::RawInput::default();
        input.events.push(Event::PointerButton {
            pos: egui::Pos2::ZERO,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        if activating {
            input.events.push(Event::WindowFocused(true));
        }
        let mut state =
            egui::InputState::default().begin_pass(input, false, 1.0, Default::default());
        let reply = QueryPointerReply {
            mask,
            ..Default::default()
        };
        sync_pin_press(&mut state, || Some(reply));
        matches!(state.events[0], Event::PointerButton { modifiers, .. } if modifiers.alt)
    };
    let held = KeyButMask::MOD1 | KeyButMask::BUTTON1;
    assert!(press(true, held));
    assert!(!press(false, held));
    assert!(!press(true, KeyButMask::BUTTON1));
    assert!(!press(true, KeyButMask::MOD1));
}
