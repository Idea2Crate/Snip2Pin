use crate::editor::{Mark, View, annotation_meshes};
use egui::{Context, LayerId, Painter, Rect, Shape, Ui, ViewportId, layers::ShapeIdx};
use std::{collections::HashMap, sync::Arc};

pub fn install(ctx: &Context) {
    ctx.add_plugin(AnnotationPainting::default());
}

struct Draw {
    layer: LayerId,
    clip: Rect,
    opacity: f32,
    slot: ShapeIdx,
    view: View,
    marks: Vec<Arc<Mark>>,
}

impl Draw {
    fn paint(self, ctx: &Context) {
        let view = self.view;
        let shapes = annotation_meshes(ctx, self.marks.iter().map(Arc::as_ref), view.pixels)
            .map(|mut mesh| {
                for vertex in &mut mesh.vertices {
                    vertex.pos = view.point(vertex.pos);
                }
                Shape::mesh(mesh)
            })
            .collect();
        let mut painter = Painter::new(ctx.clone(), self.layer, self.clip);
        painter.set_opacity(self.opacity);
        painter.set(self.slot, Shape::Vec(shapes));
    }
}

#[derive(Default)]
struct AnnotationPainting {
    pending: HashMap<ViewportId, Vec<Draw>>,
}

impl egui::Plugin for AnnotationPainting {
    fn debug_name(&self) -> &'static str {
        "Editor annotation painting"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        // Text elsewhere in the viewport can grow the atlas. Normalize the
        // annotation UVs only after the frame's widgets have finished laying out.
        if let Some(draws) = self.pending.remove(&ui.ctx().viewport_id())
            && !ui.ctx().will_discard()
        {
            for draw in draws {
                draw.paint(ui.ctx());
            }
        }
    }
}

pub(super) fn annotations(painter: &Painter, view: View, marks: Vec<Arc<Mark>>) {
    if marks.is_empty() || !painter.is_visible() {
        return;
    }
    let draw = Draw {
        layer: painter.layer_id(),
        clip: painter.clip_rect(),
        opacity: painter.opacity(),
        slot: painter.add(Shape::Noop),
        view,
        marks,
    };
    let ctx = painter.ctx();
    if let Some(plugin) = ctx.plugin_opt::<AnnotationPainting>() {
        plugin
            .lock()
            .pending
            .entry(ctx.viewport_id())
            .or_default()
            .push(draw);
    } else {
        draw.paint(ctx);
    }
}
