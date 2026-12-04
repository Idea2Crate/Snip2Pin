use super::*;

#[test]
fn mirrored_render_fills_content_and_hover_has_no_action_buttons() {
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 100.0));
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(bounds),
            events: vec![Event::PointerMoved(bounds.center())],
            ..Default::default()
        },
        |ui| {
            show(
                ui,
                7,
                &texture,
                Interaction {
                    orientation: Orientation {
                        horizontal: true,
                        vertical: true,
                    },
                    focused: true,
                    ..Default::default()
                },
                &|_| {},
                |_| {},
            );
        },
    );
    output.textures_delta.clear();
    let mesh = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id == texture.id() => Some(mesh),
            _ => None,
        })
        .unwrap();
    assert_eq!(mesh.calc_bounds(), bounds);
    assert!(
        mesh.vertices
            .iter()
            .any(|vertex| vertex.pos == bounds.min && vertex.uv == egui::pos2(1.0, 1.0))
    );
    assert_eq!(
        output
            .shapes
            .iter()
            .filter(|shape| matches!(shape.shape, egui::Shape::Rect(_)))
            .count(),
        1
    );
}

#[test]
fn native_resize_is_a_single_semantic_request_in_a_narrow_edge_band() {
    for distance in [1.0, 8.0, 20.0] {
        let ctx = egui::Context::default();
        let texture = texture(&ctx);
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 100.0));
        let point = egui::pos2(bounds.right() - distance, bounds.center().y);
        let host = RefCell::new(Vec::new());
        let actions = RefCell::new(Vec::new());
        for events in [
            vec![Event::PointerMoved(point)],
            vec![pointer(point, true)],
            vec![Event::PointerMoved(point - egui::vec2(250.0, 0.0))],
            vec![pointer(point, false)],
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(bounds),
                    ..Default::default()
                },
                |ui| {
                    show(
                        ui,
                        7,
                        &texture,
                        Interaction {
                            focused: true,
                            ..Default::default()
                        },
                        &|action| actions.borrow_mut().push(action),
                        |command| host.borrow_mut().push(command),
                    );
                    if ui.ctx().current_pass_index() == 0 {
                        ui.ctx().request_discard("requests execute once");
                    }
                },
            );
            output.textures_delta.clear();
        }
        assert_eq!(
            host.borrow()
                .iter()
                .filter(|command| matches!(command, ViewportCommand::BeginResize(_)))
                .count(),
            usize::from(distance < super::super::PIN.resize_inset)
        );
        assert!(
            actions
                .borrow()
                .iter()
                .all(|action| !matches!(action, Action::Zoom(..))),
            "native resizing must not calculate geometry or flip pixels"
        );
    }
}

#[test]
fn clipboard_events_dispatch_once_and_respect_locking() {
    for locked in [false, true] {
        let ctx = egui::Context::default();
        let image = std::sync::Arc::new(egui::ColorImage::filled([1, 1], Color32::RED));
        let actions = RefCell::new(Vec::new());
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![Event::Copy, Event::Cut, Event::PasteImage(image.clone())],
                ..Default::default()
            },
            |ui| {
                route_clipboard(ui, Some((7, locked)), None, &|action| {
                    actions.borrow_mut().push(action)
                });
                if ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("clipboard once");
                }
            },
        );
        output.textures_delta.clear();
        let mut expected = vec![Action::TransferImage { id: 7, cut: false }];
        if !locked {
            expected.push(Action::TransferImage { id: 7, cut: true });
        }
        expected.push(Action::Paste {
            image: Some(image),
            source_pin: None,
        });
        assert_eq!(*actions.borrow(), expected);
    }
}
