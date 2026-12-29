use super::{egui, overlay};

// Unmapping can leave winit's cached X11 focus set even after the WM has
// restored another application. Release the window with the selection.
pub(crate) const IDLE_VISIBILITY: Option<bool> = None;

pub(crate) fn restore_size(_: bool) -> bool {
    false
}

// A slow X11 display can delay another display's redraw. eframe's fallback
// drains deferred viewport input without delivering it (egui#9297). Immediate
// viewports keep the mouse events until the root actually paints the selection.
pub(crate) const GROUP_MULTI_DISPLAY_CAPTURE: bool = true;

pub(crate) fn input_ready(ui: &egui::Ui, selection: &mut overlay::Selection, active: bool) -> bool {
    // X11 ignores focus requests before mapping. Pointer entry signals mapping,
    // but Esc still goes to the previous app until the WM grants focus.
    let (entered, focused, gesture) = ui.input(|i| {
        (
            i.pointer.has_pointer(),
            i.focused,
            i.pointer.any_down() || i.pointer.any_released(),
        )
    });
    if entered && active && !focused && !gesture {
        selection.set_active(ui.ctx(), true);
        return false;
    }
    entered || gesture
}

#[test]
fn a_new_grouped_layer_waits_for_native_registration_before_taking_input() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let id = egui::ViewportId::from_hash_of("new monitor");
    let mut output = ctx.run_ui(Default::default(), |ui| {
        super::show(ui.ctx(), id, Default::default(), true, false, |_, _| {
            panic!("unregistered viewports cannot be painted synchronously")
        });
    });
    output.textures_delta.clear();
    let layer = &output.viewport_output[&id];
    assert!(layer.viewport_ui_cb.is_some());
    assert_eq!(layer.builder.visible, Some(false));
    assert_eq!(layer.builder.mouse_passthrough, Some(true));
    assert!(
        output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::RequestPaintWhileHidden)
    );
}
