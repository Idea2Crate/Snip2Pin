use super::egui;

// Unmapping can leave winit's cached X11 focus set even after the WM has
// restored another application. Release the window with the selection.
pub(crate) const IDLE_VISIBILITY: Option<bool> = None;

// A slow X11 display can delay another display's redraw. eframe's fallback
// drains deferred viewport input without delivering it (egui#9297). Immediate
// viewports keep the mouse events until the root actually paints the selection.
pub(crate) const GROUP_MULTI_DISPLAY_CAPTURE: bool = true;

pub(crate) fn input_ready(ui: &egui::Ui) -> bool {
    // winit ignores Focus until X11 maps the window. Entering the mapped
    // layer delivers a pointer position even when the mouse hasn't moved.
    ui.input(|input| input.pointer.has_pointer() || input.pointer.any_released())
}

#[test]
fn a_new_grouped_layer_waits_for_native_registration_before_taking_input() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let id = egui::ViewportId::from_hash_of("new monitor");
    let mut output = ctx.run_ui(Default::default(), |ui| {
        super::show(ui.ctx(), id, Default::default(), true, |_, _| {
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
