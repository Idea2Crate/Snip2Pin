//! One annotation-local layout for input, object bounds and transformed export.
use super::*;
use egui::{Galley, epaint::TextShape, text::LayoutJob};

pub(crate) const TEXT_PADDING: Vec2 = Vec2::new(6.0, 4.0);

pub(crate) fn placeholder_galley(ctx: &Context, font_size: f32) -> Arc<Galley> {
    let hint = crate::i18n::locale(ctx).text(crate::i18n::Text::TypeHere);
    ctx.fonts_mut(|fonts| {
        fonts.layout_no_wrap(
            hint.into(),
            FontId::proportional(font_size),
            Color32::PLACEHOLDER,
        )
    })
}

pub(super) fn placeholder_size(ctx: &Context, font_size: f32) -> Vec2 {
    placeholder_galley(ctx, font_size).size() + TEXT_PADDING * 2.0
}

/// Auto-sized text wraps at its initial available width; resizing fixes the box.
#[derive(Clone, Copy, PartialEq)]
pub enum TextBox {
    Auto { max_width: f32 },
    Fixed(Vec2),
}
impl Default for TextBox {
    fn default() -> Self {
        Self::Auto {
            max_width: f32::INFINITY,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TextLayout {
    font_size: f32,
    color: Color32,
    width: f32,
    box_size: Option<Vec2>,
}

impl Mark {
    pub(crate) fn text_layout(&self) -> TextLayout {
        let (width, box_size) = match self.text_box {
            TextBox::Auto { max_width } => (max_width, None),
            TextBox::Fixed(size) => (size.x, Some(size)),
        };
        TextLayout {
            font_size: self.style.font_size,
            color: self.style.color,
            width: (width - TEXT_PADDING.x * 2.0).max(1.0),
            box_size,
        }
    }

    pub(crate) fn text_bounds(&self, ctx: &Context) -> Rect {
        self.text_rect(|| self.text_layout().size(ctx, &self.text))
    }

    fn text_rect(&self, size: impl FnOnce() -> Vec2) -> Rect {
        self.points
            .first()
            .map_or(Rect::NOTHING, |&anchor| Rect::from_min_size(anchor, size()))
    }

    pub(crate) fn text_origin(&self) -> Pos2 {
        self.points[0] + TEXT_PADDING
    }
    /// Fit the dragged frame and return the resized mark's source bounds before translation.
    pub(super) fn fit_text_resize(
        &self,
        ctx: &Context,
        mut rect: Rect,
        axes: [i8; 2],
        scale: Vec2,
    ) -> (Self, Rect, Rect) {
        let mut mark = self.clone();
        let mut size = rect.size() / scale;
        size.x = size.x.max(TEXT_PADDING.x * 2.0 + 1.0);
        mark.text_box = TextBox::Fixed(size);
        let local_size = mark.text_layout().size(ctx, &mark.text);
        let source_bounds = mark.transform.rect(mark.text_rect(|| local_size));
        let extent = local_size * scale;
        for (axis, direction) in axes.into_iter().enumerate() {
            if direction < 0 {
                rect.min[axis] = rect.max[axis] - extent[axis];
            }
        }
        (mark, Rect::from_min_size(rect.min, extent), source_bounds)
    }

    pub(crate) fn resized_text_input(
        &self,
        ctx: &Context,
        view: View,
        rect: Rect,
        axes: [i8; 2],
    ) -> Self {
        let scale = view.mark_scale(self);
        let (mark, fitted, source_bounds) = self.fit_text_resize(ctx, rect, axes, scale);
        if fitted == view.rect(self.bounds(ctx)) {
            return self.clone();
        }
        let delta = fitted.min - view.rect(source_bounds).min;
        mark.translated(view.local_to_source().vector(delta))
    }
}

impl TextLayout {
    pub(crate) fn galley(self, ctx: &Context, text: &str) -> Arc<Galley> {
        let mut job = LayoutJob::simple(
            text.to_owned(),
            FontId::proportional(self.font_size),
            self.color,
            self.width,
        );
        job.keep_trailing_whitespace = true;
        ctx.fonts_mut(|fonts| fonts.layout_job(job))
    }

    pub(crate) fn size(self, ctx: &Context, text: &str) -> Vec2 {
        let size = if text.is_empty() {
            placeholder_size(ctx, self.font_size)
        } else {
            self.galley(ctx, text).size() + TEXT_PADDING * 2.0
        };
        self.box_size.map_or(size, |requested| {
            Vec2::new(
                requested.x.max(TEXT_PADDING.x * 2.0 + 1.0),
                requested.y.max(size.y),
            )
        })
    }

    /// Preserve the source glyph atlas and row breaks. TextEdit still owns all
    /// cursor/selection/IME behavior, using the same transformed glyph metrics.
    pub(crate) fn editing_galley(self, ctx: &Context, text: &str, scale: Vec2) -> Arc<Galley> {
        scale_text_galley(self.galley(ctx, text), scale)
    }
}

pub(crate) fn scale_text_galley(galley: Arc<Galley>, scale: Vec2) -> Arc<Galley> {
    if scale == Vec2::splat(1.0) {
        return galley;
    }
    let mut shape = TextShape::new(Pos2::ZERO, galley, Color32::WHITE);
    shape.transform(egui::emath::TSTransform::from_scaling(scale.y));
    let galley = Arc::make_mut(&mut shape.galley);
    let stretch = scale.x / scale.y;
    let stretch_rect = |rect: &mut Rect| {
        rect.min.x *= stretch;
        rect.max.x *= stretch;
    };
    stretch_rect(&mut galley.rect);
    stretch_rect(&mut galley.mesh_bounds);
    for placed in &mut galley.rows {
        placed.pos.x *= stretch;
        let row = Arc::make_mut(&mut placed.row);
        row.size.x *= stretch;
        stretch_rect(&mut row.visuals.mesh_bounds);
        for vertex in &mut row.visuals.mesh.vertices {
            vertex.pos.x *= stretch;
        }
        // TextShape transforms visual positions; TextEdit also needs per-glyph hit metrics.
        for glyph in &mut row.glyphs {
            glyph.pos.x *= scale.x;
            glyph.pos.y *= scale.y;
            glyph.advance_width *= scale.x;
            glyph.line_height *= scale.y;
            glyph.font_ascent *= scale.y;
            glyph.font_height *= scale.y;
            glyph.font_face_ascent *= scale.y;
            glyph.font_face_height *= scale.y;
        }
    }
    shape.galley
}
