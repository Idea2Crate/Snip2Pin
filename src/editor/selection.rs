//! Object edits use source coordinates and one history entry per completed drag.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Crop,
    Mark(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Move,
    Resize([i8; 2]),
    Endpoint(usize),
}

pub struct TextDraft {
    pub mark: Mark,
    pub index: Option<usize>,
    pub focus: bool,
    pub(crate) composing: bool,
    pub(crate) drag: Option<TextFrameDrag>,
}
pub(crate) struct TextFrameDrag {
    pub before: Mark,
    pub rect: Rect,
    pub origin: Pos2,
    pub resize_axes: Option<[i8; 2]>,
}
pub(super) struct Drag {
    before: Arc<Revision>,
    kind: DragKind,
    preview: Revision,
}
enum DragKind {
    Canvas { origin: Pos2, action: CanvasDrag },
    Style(usize),
}
enum CanvasDrag {
    Crop,
    Draw(Mark),
    Transform {
        selection: Selection,
        handle: Handle,
        bounds: Rect,
    },
}

pub(super) struct CopiedMark {
    mark: Mark,
    offset: f32,
}
const PASTE_OFFSET_PIXELS: f32 = 16.0;

impl Mark {
    pub fn bounds(&self, ctx: &Context) -> Rect {
        self.transform.rect(if self.tool == Tool::Text {
            self.text_bounds(ctx)
        } else {
            Rect::from_points(&self.points)
        })
    }
    pub fn translated(&self, delta: Vec2) -> Self {
        let mut mark = self.clone();
        let delta = self.transform.inverse().vector(delta);
        for point in &mut mark.points {
            *point += delta;
        }
        mark
    }
}

impl Document {
    fn save_text(&mut self, mark: Mark, index: &mut Option<usize>) -> bool {
        let empty = mark.text.trim().is_empty();
        if empty && index.is_none() {
            return false;
        }
        let mut next = self.revision().clone();
        match (*index, empty) {
            (Some(position), true) => {
                next.marks.remove(position);
                *index = None;
            }
            (Some(position), false) => next.marks[position] = Arc::new(mark),
            (None, _) => {
                *index = Some(next.marks.len());
                next.marks.push(Arc::new(mark));
            }
        }
        self.change(next)
    }
}

impl Session {
    /// A crop history transition changes the displayed pixel region as well.
    pub fn history(&mut self, action: HistoryAction) -> Option<CropChange> {
        self.finish_drag(false);
        self.commit_text(true);
        let before = self.document.revision().crop;
        match action {
            HistoryAction::Undo => self.document.undo(),
            HistoryAction::Redo => self.document.redo(),
        }
        // Mark indices can change across revisions. The crop tool can still
        // adjust the single crop region in the restored revision.
        self.selected = (self.tool == Tool::Crop).then_some(Selection::Crop);
        if self.document.revision().crop != before {
            self.update_crop_view()
        } else {
            None
        }
    }
    /// Object clipboard lives only for this editing transaction, never in the OS.
    pub fn clipboard(&mut self, ctx: &Context, action: ClipboardAction) -> bool {
        if !self.is_active() {
            return false;
        }
        self.finish_drag(false);
        self.commit_text(true);
        match action {
            ClipboardAction::Copy | ClipboardAction::Cut => {
                let Some(Selection::Mark(index)) = self.selected else {
                    return false;
                };
                let Some(mark) = self.document.revision().marks.get(index) else {
                    return false;
                };
                self.copied_mark = Some(CopiedMark {
                    mark: (**mark).clone(),
                    offset: if action == ClipboardAction::Cut {
                        0.0
                    } else {
                        PASTE_OFFSET_PIXELS
                    },
                });
                if action == ClipboardAction::Cut {
                    self.delete_selected();
                }
            }
            ClipboardAction::Paste => {
                let Some(copied) = self.copied_mark.as_mut() else {
                    return false;
                };
                let mut delta = Vec2::ZERO;
                // A cut restores the exact source position on its first paste,
                // including marks that extend beyond the visible image.
                if copied.offset > 0.0 {
                    let bounds = copied.mark.bounds(ctx);
                    if !bounds.is_finite() {
                        return false;
                    }
                    for (axis, flipped) in [self.orientation.horizontal, self.orientation.vertical]
                        .into_iter()
                        .enumerate()
                    {
                        let lower = self.view.min[axis] - bounds.min[axis];
                        let upper = self.view.max[axis] - bounds.max[axis];
                        if lower > upper {
                            delta[axis] = lower;
                            continue;
                        }
                        let (offset, forward, backward) = if flipped {
                            (-copied.offset, -lower, upper)
                        } else {
                            (copied.offset, upper, -lower)
                        };
                        let toward_space = if forward < PASTE_OFFSET_PIXELS && backward > forward {
                            -offset
                        } else {
                            offset
                        };
                        delta[axis] = toward_space.clamp(lower, upper);
                    }
                }
                let mark = copied.mark.translated(delta);
                copied.offset += PASTE_OFFSET_PIXELS;
                self.style = mark.style;
                let index = self.document.revision().marks.len();
                self.document.add(mark);
                self.tool = Tool::Select;
                self.selected = Some(Selection::Mark(index));
            }
        }
        true
    }
    pub fn apply_style(&mut self, style: MarkStyle, preview: bool) {
        self.style = style;
        if let Some(draft) = &mut self.text_edit {
            draft.mark.style = style;
            return;
        }
        let Some(Selection::Mark(index)) = self.selected else {
            return;
        };
        let mut next = self.document.revision().clone();
        let Some(mark) = next.marks.get_mut(index) else {
            return;
        };
        if self.canvas_dragging() {
            self.finish_drag(false);
        }
        Arc::make_mut(mark).style = style;
        if preview {
            self.drag = Some(Drag {
                before: self.document.history.current.clone(),
                kind: DragKind::Style(index),
                preview: next,
            });
        } else {
            self.document.change(next);
        }
    }
    pub fn style_dragging(&self) -> bool {
        matches!(
            self.drag.as_ref().map(|drag| &drag.kind),
            Some(DragKind::Style(_))
        )
    }
    fn load_style(&mut self, index: usize) {
        if let Some(mark) = self.document.revision().marks.get(index) {
            self.style = mark.style;
        }
    }
    pub fn revision(&self) -> &Revision {
        self.drag
            .as_ref()
            .map_or_else(|| self.document.revision(), |drag| &drag.preview)
    }
    pub fn select_tool(&mut self, tool: Tool) {
        self.commit_text(true);
        self.finish_drag(false);
        self.tool = tool;
        self.selected = (tool == Tool::Crop).then_some(Selection::Crop);
    }
    pub fn selection_bounds(&self, ctx: &Context) -> Option<Rect> {
        match self.selected? {
            Selection::Crop => Some(self.revision().crop),
            Selection::Mark(index) => self
                .revision()
                .marks
                .get(index)
                .map(|mark| mark.bounds(ctx)),
        }
    }
    /// Start a drag at a source pixel with the new mark's local-to-source transform.
    pub fn draw(&mut self, point: Pos2, transform: Transform) {
        self.commit_text(true);
        let action = if self.tool == Tool::Crop {
            CanvasDrag::Crop
        } else {
            CanvasDrag::Draw(Mark {
                tool: self.tool,
                points: vec![transform.inverse().point(point)],
                style: self.style,
                text: String::new(),
                text_box: TextBox::default(),
                transform,
            })
        };
        self.drag = Some(Drag {
            before: self.document.history.current.clone(),
            kind: DragKind::Canvas {
                origin: point,
                action,
            },
            preview: self.document.revision().clone(),
        });
        self.selected = None;
    }
    pub fn transform(&mut self, ctx: &Context, target: Selection, handle: Handle, point: Pos2) {
        self.commit_text(true);
        self.selected = Some(target);
        if let Selection::Mark(index) = target {
            self.load_style(index);
        }
        self.drag = Some(Drag {
            before: self.document.history.current.clone(),
            kind: DragKind::Canvas {
                origin: point,
                action: CanvasDrag::Transform {
                    selection: target,
                    handle,
                    bounds: self.selection_bounds(ctx).unwrap_or(Rect::NOTHING),
                },
            },
            preview: self.document.revision().clone(),
        });
    }
    pub fn canvas_dragging(&self) -> bool {
        matches!(
            self.drag.as_ref().map(|drag| &drag.kind),
            Some(DragKind::Canvas { .. })
        )
    }
    pub fn drag_to(&mut self, ctx: &Context, point: Pos2) {
        self.drag_canvas(ctx, point, false, std::iter::empty());
    }
    /// Freehand strokes use all samples from a frame. Other tools need only
    /// the final position, so they still update their preview once per frame.
    pub(crate) fn drag_canvas(
        &mut self,
        ctx: &Context,
        point: Pos2,
        square: bool,
        samples: impl Iterator<Item = Pos2>,
    ) {
        let Some(Drag {
            before,
            kind: DragKind::Canvas { origin, action },
            preview,
        }) = &mut self.drag
        else {
            return;
        };
        let mut next = (**before).clone();
        match action {
            CanvasDrag::Transform { .. } if point == *origin => {}
            CanvasDrag::Transform {
                selection,
                handle,
                bounds,
            } => match *selection {
                Selection::Crop => {
                    next.crop = transformed_rect(before.crop, *handle, point, *origin, self.view);
                }
                Selection::Mark(index) => {
                    if let Some(original) = before.marks.get(index) {
                        let mut mark = (**original).clone();
                        match *handle {
                            Handle::Move => mark = mark.translated(point - *origin),
                            Handle::Endpoint(endpoint) => {
                                let transform = mark.transform;
                                if let Some(position) = mark.points.get_mut(endpoint) {
                                    *position = transform.inverse().point(
                                        (transform.point(*position) + (point - *origin))
                                            .clamp(self.view.min, self.view.max),
                                    );
                                }
                            }
                            Handle::Resize(axes) => {
                                let rect =
                                    transformed_rect(*bounds, *handle, point, *origin, self.view);
                                if mark.tool == Tool::Text {
                                    let (resized, fitted, source_bounds) = mark.fit_text_resize(
                                        ctx,
                                        rect,
                                        axes,
                                        mark.transform.scale.abs(),
                                    );
                                    if fitted != *bounds {
                                        mark = resized.translated(fitted.min - source_bounds.min);
                                    }
                                } else {
                                    let local = mark.transform.inverse().rect(rect);
                                    mark.points = vec![local.min, local.max];
                                }
                            }
                        }
                        next.marks[index] = Arc::new(mark);
                    }
                }
            },
            CanvasDrag::Crop => {
                let crop = Rect::from_two_pos(*origin, point);
                if crop.is_positive() {
                    next.crop =
                        Rect::from_min_max(crop.min.floor(), crop.max.ceil()).intersect(self.view);
                }
            }
            CanvasDrag::Draw(stroke) => {
                let inverse = stroke.transform.inverse();
                let mut local = inverse.point(point);
                if square && stroke.tool == Tool::Rectangle {
                    let origin = stroke.points[0];
                    let delta = local - origin;
                    let side = delta.abs().min_elem();
                    local = origin + Vec2::new(delta.x.signum(), delta.y.signum()) * side;
                }
                if stroke.tool == Tool::Pen {
                    for sample in samples.map(|point| inverse.point(point)).chain([local]) {
                        if stroke.points.last() != Some(&sample) {
                            stroke.points.push(sample);
                        }
                    }
                } else {
                    stroke.points.truncate(1);
                    stroke.points.push(local);
                }
                next.marks.push(Arc::new(stroke.clone()));
            }
        }
        *preview = next;
    }
    pub fn finish_drag(&mut self, apply: bool) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        if !apply {
            if let DragKind::Style(index) = drag.kind {
                self.load_style(index);
            }
            return false;
        }
        if let DragKind::Canvas {
            action: CanvasDrag::Draw(mark),
            ..
        } = &drag.kind
            && mark.tool != Tool::Pen
            && (mark.points.len() < 2 || mark.points[0] == mark.points[1])
        {
            return false;
        }
        if !self.document.change(drag.preview) {
            return false;
        }
        self.selected = Some(match drag.kind {
            DragKind::Style(index) => Selection::Mark(index),
            DragKind::Canvas { action, .. } => match action {
                CanvasDrag::Crop => Selection::Crop,
                CanvasDrag::Draw(_) => Selection::Mark(self.document.revision().marks.len() - 1),
                CanvasDrag::Transform { selection, .. } => selection,
            },
        });
        true
    }
    /// Open an existing mark or create a text box at a source pixel.
    pub fn begin_text(
        &mut self,
        ctx: &Context,
        point: Pos2,
        index: Option<usize>,
        transform: Transform,
    ) {
        self.commit_text(true);
        self.finish_drag(false);
        let mark = index
            .and_then(|index| self.document.revision().marks.get(index))
            .map(|mark| (**mark).clone())
            .unwrap_or_else(|| {
                let inverse = transform.inverse();
                let bounds = inverse.rect(self.view);
                let extent = text::placeholder_size(ctx, self.style.font_size);
                let anchor = inverse
                    .point(point)
                    .clamp(bounds.min, (bounds.max - extent).max(bounds.min));
                Mark {
                    tool: Tool::Text,
                    points: vec![anchor],
                    style: self.style,
                    text: String::new(),
                    text_box: TextBox::Auto {
                        max_width: bounds.right() - anchor.x,
                    },
                    transform,
                }
            });
        self.style = mark.style;
        self.selected = index.map(Selection::Mark);
        self.text_edit = Some(TextDraft {
            mark,
            index,
            focus: true,
            composing: false,
            drag: None,
        });
    }
    pub fn commit_text(&mut self, apply: bool) -> bool {
        let Some(mut draft) = self.text_edit.take() else {
            return false;
        };
        if !apply {
            return false;
        }
        let changed = self.document.save_text(draft.mark, &mut draft.index);
        self.selected = draft.index.map(Selection::Mark);
        changed
    }
    pub(crate) fn checkpoint_text_drag(&mut self, before: Mark) {
        if !before.text.trim().is_empty()
            && let Some(draft) = &mut self.text_edit
        {
            self.document.save_text(before, &mut draft.index);
            self.selected = draft.index.map(Selection::Mark);
        }
    }

    /// Save the frame geometry and resume typing in the same draft.
    pub(crate) fn finish_text_drag(&mut self) -> bool {
        let Some(draft) = &mut self.text_edit else {
            return false;
        };
        draft.focus = true;
        if draft.mark.text.trim().is_empty() {
            return false;
        }
        draft.composing = false;
        self.document
            .save_text(draft.mark.clone(), &mut draft.index);
        self.selected = draft.index.map(Selection::Mark);
        true
    }
    pub fn nudge(&mut self, delta: Vec2) {
        self.finish_drag(false);
        let mut next = self.document.revision().clone();
        match self.selected {
            Some(Selection::Crop) => {
                let delta =
                    delta.clamp(self.view.min - next.crop.min, self.view.max - next.crop.max);
                next.crop = next.crop.translate(delta);
            }
            Some(Selection::Mark(index)) => {
                if let Some(mark) = next.marks.get(index) {
                    next.marks[index] = Arc::new(mark.translated(delta));
                }
            }
            None => return,
        }
        self.document.change(next);
    }
    pub fn delete_selected(&mut self) {
        self.finish_drag(false);
        let mut next = self.document.revision().clone();
        match self.selected.take() {
            Some(Selection::Mark(index)) if index < next.marks.len() => {
                next.marks.remove(index);
            }
            Some(Selection::Crop) => next.crop = self.view,
            _ => return,
        }
        self.document.change(next);
    }
}

pub(crate) fn transformed_rect(
    rect: Rect,
    handle: Handle,
    point: Pos2,
    origin: Pos2,
    limit: Rect,
) -> Rect {
    if handle == Handle::Move {
        return rect.translate((point - origin).clamp(limit.min - rect.min, limit.max - rect.max));
    }
    let Handle::Resize(axes) = handle else {
        return rect;
    };
    let delta = point - origin;
    let mut rect = rect;
    for axis in 0..2 {
        if delta[axis] == 0.0 {
            continue;
        }
        if axes[axis] < 0 {
            rect.min[axis] = (rect.min[axis] + delta[axis])
                .round()
                .clamp(limit.min[axis], (rect.max[axis] - 1.0).max(limit.min[axis]));
        }
        if axes[axis] > 0 {
            rect.max[axis] = (rect.max[axis] + delta[axis])
                .round()
                .clamp((rect.min[axis] + 1.0).min(limit.max[axis]), limit.max[axis]);
        }
    }
    rect
}
