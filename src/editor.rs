//! Non-destructive edits with annotation-local geometry mapped to source pixels.
use crate::{
    capture,
    geometry::PixelRect,
    pin::{CropChange, Orientation},
};
use egui::{Color32, ColorImage, Context, FontId, Mesh, Pos2, Rect, Shape, Stroke, Vec2};
use std::sync::Arc;

mod clipboard;
mod placement;
mod raster;
mod selection;
mod stroke;
mod text;
mod transform;
pub(crate) use clipboard::ClipboardDocument;
pub use placement::EditorPlacement;
pub use selection::{Handle, Selection, TextDraft};
pub(crate) use selection::{TextFrameDrag, transformed_rect};
pub use stroke::{ArrowHead, LineStyle, ShapeKind, StrokeStyle};
pub use text::TextBox;
pub(crate) use text::{TEXT_PADDING, placeholder_galley, scale_text_galley};
pub use transform::Transform;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardAction {
    Copy,
    Cut,
    Paste,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryAction {
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    Select,
    #[default]
    Crop,
    Arrow,
    Rectangle,
    Pen,
    Text,
}
impl Tool {
    pub const ALL: [Self; 6] = [
        Self::Select,
        Self::Crop,
        Self::Arrow,
        Self::Rectangle,
        Self::Pen,
        Self::Text,
    ];
    pub fn text(self) -> crate::i18n::Text {
        use crate::i18n::Text;
        match self {
            Self::Select => Text::SelectObject,
            Self::Crop => Text::Crop,
            Self::Arrow => Text::Arrow,
            Self::Rectangle => Text::ShapeTool,
            Self::Pen => Text::Pen,
            Self::Text => Text::TextTool,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct MarkStyle {
    pub color: Color32,
    pub line_width: f32,
    pub font_size: f32,
    pub stroke: StrokeStyle,
}

impl Default for MarkStyle {
    fn default() -> Self {
        Self {
            color: Color32::from_rgb(225, 65, 65),
            line_width: 2.0,
            font_size: 24.0,
            stroke: StrokeStyle::default(),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Mark {
    pub tool: Tool,
    pub points: Vec<Pos2>,
    pub style: MarkStyle,
    pub text: String,
    pub text_box: TextBox,
    pub transform: Transform,
}

impl Mark {
    fn shapes(&self, ctx: &Context) -> Vec<Shape> {
        let Some(&start) = self.points.first() else {
            return vec![];
        };
        let end = self.points.last().copied().unwrap_or(start);
        let style = self.style;
        let stroke = Stroke::new(style.line_width, style.color);
        let mut shapes = Vec::new();
        match self.tool {
            Tool::Select | Tool::Crop => {}
            Tool::Pen if self.points.len() == 1 => shapes.push(Shape::circle_filled(
                start,
                style.line_width / 2.0,
                style.color,
            )),
            Tool::Pen => shapes.push(Shape::line(self.points.clone(), stroke)),
            Tool::Rectangle | Tool::Arrow => {
                shapes.extend(stroke::shapes(self.tool, style.stroke, start, end, stroke))
            }
            Tool::Text => {
                let galley = self.text_layout().galley(ctx, &self.text);
                shapes.push(Shape::galley(self.text_origin(), galley, style.color));
            }
        }
        shapes
    }
}

pub(crate) fn annotation_meshes<'a>(
    ctx: &'a Context,
    marks: impl IntoIterator<Item = &'a Mark>,
    clip: Rect,
) -> impl Iterator<Item = Mesh> + 'a {
    // Lay out all text before tessellation normalizes UVs to the font atlas size.
    let laid_out: Vec<_> = marks
        .into_iter()
        .map(|mark| (mark.transform, mark.shapes(ctx)))
        .collect();
    laid_out.into_iter().flat_map(move |(transform, shapes)| {
        ctx.tessellate(
            shapes
                .into_iter()
                .map(|shape| egui::epaint::ClippedShape::new(Rect::EVERYTHING, shape))
                .collect(),
            ctx.pixels_per_point(),
        )
        .into_iter()
        .filter_map(move |primitive| match primitive.primitive {
            egui::epaint::Primitive::Mesh(mut mesh) => {
                for vertex in &mut mesh.vertices {
                    vertex.pos = transform.point(vertex.pos);
                }
                mesh.calc_bounds().intersects(clip).then_some(mesh)
            }
            _ => None,
        })
    })
}

#[derive(Clone, PartialEq)]
pub struct Revision {
    pub crop: Rect,
    pub marks: Vec<Arc<Mark>>,
}

#[derive(Clone)]
struct History {
    current: Arc<Revision>,
    undo: Vec<Arc<Revision>>,
    redo: Vec<Arc<Revision>>,
}

pub struct Document {
    original: Arc<ColorImage>,
    history: History,
}

impl Document {
    pub fn new(original: Arc<ColorImage>) -> Self {
        let crop = Rect::from_min_size(
            Pos2::ZERO,
            Vec2::from(original.resolution().map(|n| n as f32)),
        );
        Self {
            original,
            history: History {
                current: Arc::new(Revision {
                    crop,
                    marks: vec![],
                }),
                undo: vec![],
                redo: vec![],
            },
        }
    }
    pub fn revision(&self) -> &Revision {
        &self.history.current
    }
    fn change(&mut self, next: Revision) -> bool {
        if next == *self.history.current {
            return false;
        }
        self.history.undo.push(self.history.current.clone());
        self.history.current = Arc::new(next);
        self.history.redo.clear();
        true
    }
    pub fn add(&mut self, mark: Mark) {
        if mark.points.is_empty() || (mark.tool == Tool::Text && mark.text.trim().is_empty()) {
            return;
        }
        let mut next = self.revision().clone();
        next.marks.push(Arc::new(mark));
        self.change(next);
    }
    pub fn crop(&mut self, rect: Rect) {
        let full = Rect::from_min_size(
            Pos2::ZERO,
            Vec2::from(self.original.resolution().map(|n| n as f32)),
        );
        let rect = rect.intersect(full);
        if !rect.is_finite() || !rect.is_positive() {
            return;
        }
        let crop = Rect::from_min_max(rect.min.floor(), rect.max.ceil()).intersect(full);
        let mut next = self.revision().clone();
        next.crop = crop;
        self.change(next);
    }
    pub fn undo(&mut self) {
        if let Some(previous) = self.history.undo.pop() {
            self.history.redo.push(self.history.current.clone());
            self.history.current = previous;
        }
    }
    pub fn redo(&mut self) {
        if let Some(next) = self.history.redo.pop() {
            self.history.undo.push(self.history.current.clone());
            self.history.current = next;
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }
    pub fn render(&self, ctx: &Context) -> Option<Arc<ColorImage>> {
        let revision = self.revision();
        let crop = revision.crop;
        let mut image = capture::crop(
            &self.original,
            PixelRect {
                x: crop.min.x as u32,
                y: crop.min.y as u32,
                width: crop.width() as u32,
                height: crop.height() as u32,
            },
        )?;
        let meshes = annotation_meshes(ctx, revision.marks.iter().map(Arc::as_ref), crop)
            .collect::<Vec<_>>();
        if !meshes.is_empty() {
            let atlas = meshes
                .iter()
                .flat_map(|mesh| &mesh.vertices)
                .any(|vertex| vertex.uv != egui::epaint::WHITE_UV)
                .then(|| ctx.fonts(|fonts| fonts.image()));
            let target = Arc::make_mut(&mut image);
            for mesh in meshes {
                raster::paint(target, atlas.as_ref(), &mesh, crop.min);
            }
        }
        Some(image)
    }
}

#[derive(Clone, Copy)]
pub struct View {
    pub image: Rect,
    pub pixels: Rect,
    pub orientation: Orientation,
}
impl View {
    pub fn point(self, point: Pos2) -> Pos2 {
        let mut fraction = (point - self.pixels.min) / self.pixels.size();
        if self.orientation.horizontal {
            fraction.x = 1.0 - fraction.x;
        }
        if self.orientation.vertical {
            fraction.y = 1.0 - fraction.y;
        }
        self.image.min + fraction * self.image.size()
    }
    pub fn pixel(self, point: Pos2) -> Pos2 {
        let mut fraction = (point - self.image.min) / self.image.size();
        if self.orientation.horizontal {
            fraction.x = 1.0 - fraction.x;
        }
        if self.orientation.vertical {
            fraction.y = 1.0 - fraction.y;
        }
        (self.pixels.min + fraction * self.pixels.size()).clamp(self.pixels.min, self.pixels.max)
    }
    pub fn rect(self, rect: Rect) -> Rect {
        Rect::from_two_pos(self.point(rect.min), self.point(rect.max))
    }
}

pub struct FinishedEdit {
    pub pixels: Option<Arc<ColorImage>>,
    pub crop: Option<CropChange>,
}

/// A transaction may be cancelled without discarding previously committed undo history.
pub struct Session {
    pub generation: u64,
    pub document: Document,
    pub tool: Tool,
    pub style: MarkStyle,
    pub text_edit: Option<TextDraft>,
    pub style_open: bool,
    pub selected: Option<Selection>,
    /// Fixed for the current edit, while window flips are disabled.
    pub(crate) orientation: Orientation,
    pub view: Rect,
    pub texture: Option<egui::TextureHandle>,
    /// Manually placed toolbar origin in host coordinates, for this edit only.
    pub toolbar_position: Option<Pos2>,
    pub(crate) toolbar_grab: Option<Vec2>,
    checkpoint: Option<History>,
    drag: Option<selection::Drag>,
    copied_mark: Option<selection::CopiedMark>,
}
impl Session {
    pub fn new(pixels: Arc<ColorImage>) -> Self {
        Self::from_document(Document::new(pixels))
    }
    fn from_document(document: Document) -> Self {
        let view = document.revision().crop;
        Self {
            generation: 0,
            document,
            tool: Tool::Crop,
            style: MarkStyle::default(),
            text_edit: None,
            style_open: false,
            selected: Some(Selection::Crop),
            orientation: Orientation::default(),
            view,
            texture: None,
            toolbar_position: None,
            toolbar_grab: None,
            checkpoint: None,
            drag: None,
            copied_mark: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.checkpoint.is_some()
    }

    pub fn active_generation(&self) -> Option<u64> {
        self.is_active().then_some(self.generation)
    }

    /// Reuse the displayed texture when it already holds the document's source pixels.
    pub fn begin(
        &mut self,
        ctx: &Context,
        orientation: Orientation,
        displayed: Option<(&Arc<ColorImage>, &egui::TextureHandle)>,
    ) {
        if self.is_active() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.checkpoint = Some(self.document.history.clone());
        self.view = self.document.revision().crop;
        self.orientation = orientation;
        self.drag = None;
        self.text_edit = None;
        self.style_open = false;
        self.copied_mark = None;
        self.selected = (self.tool == Tool::Crop).then_some(Selection::Crop);
        let image = &self.document.original;
        self.texture = Some(match displayed {
            Some((pixels, texture)) if Arc::ptr_eq(image, pixels) => texture.clone(),
            _ => ctx.load_texture("editor-source", image.clone(), egui::TextureOptions::LINEAR),
        });
    }
    /// Finish the transaction, returning any new pixels and crop geometry.
    pub fn finish(&mut self, ctx: &Context, apply: bool) -> FinishedEdit {
        let pixels = if apply {
            self.finish_drag(true);
            self.commit_text(true);
            let unchanged = self
                .checkpoint
                .as_ref()
                .is_some_and(|saved| saved.current == self.document.history.current);
            let pixels = (!unchanged).then(|| self.document.render(ctx)).flatten();
            self.end(unchanged || pixels.is_some());
            pixels
        } else {
            self.end(false);
            None
        };
        FinishedEdit {
            pixels,
            crop: self.update_crop_view(),
        }
    }
    fn update_crop_view(&mut self) -> Option<CropChange> {
        let to = self.document.revision().crop;
        let from = std::mem::replace(&mut self.view, to);
        CropChange::new(from, to)
    }
    fn end(&mut self, apply: bool) {
        if let Some(history) = self.checkpoint.take()
            && !apply
        {
            self.document.history = history;
        }
        self.texture = None;
        self.toolbar_position = None;
        self.toolbar_grab = None;
        self.drag = None;
        self.text_edit = None;
        self.style_open = false;
        self.copied_mark = None;
        self.selected = None;
    }
    pub fn uv(&self) -> Rect {
        let size = Vec2::from(self.document.original.resolution().map(|n| n as f32));
        let mut rect = Rect::from_min_max(
            (self.view.min.to_vec2() / size).to_pos2(),
            (self.view.max.to_vec2() / size).to_pos2(),
        );
        if self.orientation.horizontal {
            std::mem::swap(&mut rect.min.x, &mut rect.max.x);
        }
        if self.orientation.vertical {
            std::mem::swap(&mut rect.min.y, &mut rect.max.y);
        }
        rect
    }
}
