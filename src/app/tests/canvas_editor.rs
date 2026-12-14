use super::*;

#[test]
fn browser_lock_cancels_a_draft_and_close_releases_its_source() {
    let ctx = egui::Context::default();
    let mut sandbox = sandbox(&ctx);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        sandbox.begin_editor(1, ui.ctx());
        sandbox.close_pin(2, ui.ctx());
        let shared = snip2pin::ui::editor::get(ui.ctx(), 1).unwrap();
        shared
            .lock()
            .unwrap()
            .document
            .crop(Rect::from_min_size(Pos2::ZERO, egui::vec2(8.0, 6.0)));
        sandbox.pin_action(pin_view::Action::ToggleLock(1), ui.ctx());
        assert!(!editor_view::active(ui.ctx(), 1));
        assert_eq!(
            sandbox.session.pins[&1]
                .content
                .bitmap()
                .pixels
                .resolution(),
            [32, 24]
        );
        assert_eq!(
            shared.lock().unwrap().document.revision().crop.size(),
            egui::vec2(32.0, 24.0)
        );
        sandbox.pin_action(pin_view::Action::ToggleLock(1), ui.ctx());
        sandbox.begin_editor(1, ui.ctx());
        let retired = Arc::downgrade(&shared);
        drop(shared);
        sandbox.close_pin(1, ui.ctx());
        assert!(!editor_view::active(ui.ctx(), 1));
        assert!(retired.upgrade().is_none());
    });
    output.textures_delta.clear();
}
