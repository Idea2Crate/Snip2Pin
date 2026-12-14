use super::*;
use egui::{Color32, Rect, pos2, vec2};

#[test]
fn a_translucent_quad_has_no_shared_edge_gap_or_double_blending() {
    let mut mesh = Mesh::default();
    mesh.add_colored_rect(
        Rect::from_min_size(pos2(10.0, 20.0), vec2(8.0, 8.0)),
        Color32::from_rgba_unmultiplied(255, 0, 0, 128),
    );
    let mut target = ColorImage::filled([8, 8], Color32::TRANSPARENT);
    paint(&mut target, None, &mesh, pos2(10.0, 20.0));
    for pixel in target.pixels() {
        assert_eq!(*pixel, Color32::from_rgba_unmultiplied(255, 0, 0, 128));
    }
}

#[test]
fn a_long_diagonal_strip_paints_only_its_pixels_through_a_crop() {
    let origin = pos2(37.0, 91.0);
    let color = Color32::from_rgba_unmultiplied(255, 0, 0, 128);
    let mut mesh = Mesh::default();
    for point in [
        vec2(-8.0, -8.75),
        vec2(136.0, 135.25),
        vec2(136.0, 136.75),
        vec2(-8.0, -7.25),
    ] {
        mesh.colored_vertex(origin + point, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 3, 2);
    let mut target = ColorImage::filled([128, 128], Color32::TRANSPARENT);
    paint(&mut target, None, &mesh, origin);
    for y in 0..target.height() {
        for x in 0..target.width() {
            let expected = if x == y { color } else { Color32::TRANSPARENT };
            assert_eq!(target[(x, y)], expected, "pixel ({x}, {y})");
        }
    }
}

#[test]
fn canvas_text_keeps_its_pixels_when_other_text_is_laid_out_in_the_same_frame() {
    use crate::editor::{Mark, Session, Tool};
    use std::sync::{Arc, Mutex};

    fn render(layout_more_text: bool) -> ColorImage {
        let ctx = egui::Context::default();
        crate::ui::editor::install_annotation_painting(&ctx);
        let size = [240, 100];
        let mut session = Session::new(Arc::new(ColorImage::filled(size, Color32::WHITE)));
        session.document.add(Mark {
            tool: Tool::Text,
            points: vec![pos2(20.0, 20.0)],
            style: crate::editor::MarkStyle {
                color: Color32::RED,
                ..Default::default()
            },
            text: "Existing text".into(),
            text_box: Default::default(),
            transform: Default::default(),
        });
        let session = Arc::new(Mutex::new(session));
        let mut output = ctx.run_ui(
            egui::RawInput {
                max_texture_side: Some(1024),
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(240.0, 100.0))),
                ..Default::default()
            },
            |ui| {
                session
                    .lock()
                    .unwrap()
                    .begin(ui.ctx(), Default::default(), None);
                crate::ui::editor::paint(ui, 1, &session, true, true, &|_| {});
                if layout_more_text {
                    let glyphs = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
                    ui.label(egui::RichText::new(glyphs).size(96.0));
                }
            },
        );
        output.textures_delta.clear();
        let atlas = ctx.fonts(|fonts| fonts.image());
        let mut target = ColorImage::filled(size, Color32::TRANSPARENT);
        for primitive in ctx.tessellate(output.shapes, output.pixels_per_point) {
            if let egui::epaint::Primitive::Mesh(mut mesh) = primitive.primitive {
                let text_indices = mesh.indices.as_chunks::<3>().0.iter().filter(|triangle| {
                    triangle
                        .iter()
                        .all(|&index| mesh.vertices[index as usize].color == Color32::RED)
                });
                mesh.indices = text_indices.flatten().copied().collect();
                paint(&mut target, Some(&atlas), &mesh, pos2(0.0, 0.0));
            }
        }
        target
    }

    let original = render(false);
    assert!(original.pixels().iter().any(|pixel| pixel.a() > 0));
    assert!(
        render(true) == original,
        "laying out other text in the same frame must preserve the annotation"
    );
}
