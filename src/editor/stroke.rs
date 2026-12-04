//! Source-pixel outlines shared by preview meshes and image export.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShapeKind {
    #[default]
    Rectangle,
    RoundedRectangle,
    Ellipse,
}
impl ShapeKind {
    pub const ALL: [Self; 3] = [Self::Rectangle, Self::RoundedRectangle, Self::Ellipse];
    pub fn text(self) -> crate::i18n::Text {
        use crate::i18n::Text;
        match self {
            Self::Rectangle => Text::Rectangle,
            Self::RoundedRectangle => Text::RoundedRectangle,
            Self::Ellipse => Text::Ellipse,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
    ShortDashed,
    Dotted,
    DashDot,
}
impl LineStyle {
    pub const ALL: [Self; 5] = [
        Self::Solid,
        Self::Dashed,
        Self::ShortDashed,
        Self::Dotted,
        Self::DashDot,
    ];
    pub fn text(self) -> crate::i18n::Text {
        use crate::i18n::Text;
        match self {
            Self::Solid => Text::SolidLine,
            Self::Dashed => Text::DashedLine,
            Self::ShortDashed => Text::ShortDashedLine,
            Self::Dotted => Text::DottedLine,
            Self::DashDot => Text::DashDotLine,
        }
    }

    /// Pattern lengths follow stroke width in the path's coordinate system.
    pub(crate) fn shapes(self, path: &[Pos2], stroke: Stroke) -> Vec<Shape> {
        let width = stroke.width;
        match self {
            Self::Solid => vec![Shape::line(path.to_vec(), stroke)],
            Self::Dashed => Shape::dashed_line(path, stroke, width * 3.0, width * 2.0),
            Self::ShortDashed => Shape::dashed_line(path, stroke, width * 1.5, width * 1.5),
            Self::Dotted => Shape::dotted_line(path, stroke.color, width * 2.5, width / 2.0),
            Self::DashDot => Shape::dashed_line_with_offset(
                path,
                stroke,
                &[width * 3.0, width],
                &[width * 2.0, width * 2.0],
                0.0,
            ),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArrowHead {
    #[default]
    None,
    Open,
    Filled,
    Circle,
    Diamond,
}
impl ArrowHead {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Open,
        Self::Filled,
        Self::Circle,
        Self::Diamond,
    ];
    pub fn text(self) -> crate::i18n::Text {
        use crate::i18n::Text;
        match self {
            Self::None => Text::ArrowNone,
            Self::Open => Text::ArrowOpen,
            Self::Filled => Text::ArrowFilled,
            Self::Circle => Text::ArrowCircle,
            Self::Diamond => Text::ArrowDiamond,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StrokeStyle {
    pub shape: ShapeKind,
    pub line: LineStyle,
    pub start: ArrowHead,
    pub end: ArrowHead,
}
impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            shape: ShapeKind::Rectangle,
            line: LineStyle::Solid,
            start: ArrowHead::None,
            end: ArrowHead::Open,
        }
    }
}

fn outline_path(rect: Rect, width: f32, shape: ShapeKind) -> Vec<Pos2> {
    let inset = (width / 2.0).min(rect.size().min_elem() / 2.0);
    let path_rect = rect.shrink(inset);
    if !path_rect.is_positive() {
        return vec![];
    }
    let mut points = Vec::new();
    match shape {
        ShapeKind::Rectangle | ShapeKind::RoundedRectangle => {
            const MAX_CORNER_PIXELS: f32 = 24.0;
            let radius = if shape == ShapeKind::RoundedRectangle {
                (rect.size().min_elem() * 0.2).min(MAX_CORNER_PIXELS)
            } else {
                0.0
            };
            egui::epaint::tessellator::path::rounded_rectangle(
                &mut points,
                egui::epaint::RoundedRect::new(path_rect, radius),
            );
        }
        ShapeKind::Ellipse => {
            const CURVE_TOLERANCE_PIXELS: f32 = 0.25;
            let radius = path_rect.size() / 2.0;
            let steps = (std::f32::consts::TAU
                * (radius.max_elem() / (8.0 * CURVE_TOLERANCE_PIXELS)).sqrt())
            .ceil()
            .clamp(24.0, 1024.0) as usize;
            for index in 0..steps {
                let angle = std::f32::consts::TAU * index as f32 / steps as f32;
                points.push(path_rect.center() + radius * Vec2::angled(angle));
            }
        }
    }
    points
}

impl Mark {
    pub(crate) fn outline_path(&self) -> Vec<Pos2> {
        let rect = Rect::from_points(&self.points);
        outline_path(rect, self.style.line_width, self.style.stroke.shape)
    }

    pub(crate) fn arrow_heads(&self) -> [Option<Shape>; 2] {
        let Some((&start, &end)) = self.points.first().zip(self.points.last()) else {
            return [None, None];
        };
        arrow_parts(
            start,
            end,
            Stroke::new(self.style.line_width, self.style.color),
            self.style.stroke,
        )
        .map_or([None, None], |arrow| arrow.heads)
    }
}

fn outline(rect: Rect, stroke: Stroke, style: StrokeStyle) -> Vec<Shape> {
    if !rect.is_finite() || !rect.is_positive() {
        return vec![];
    }
    let mut points = outline_path(rect, stroke.width, style.shape);
    let Some(first) = points.first().copied() else {
        return vec![Shape::rect_filled(rect, 0, stroke.color)];
    };
    if style.line == LineStyle::Solid {
        vec![Shape::closed_line(points, stroke)]
    } else {
        points.push(first);
        style.line.shapes(&points, stroke)
    }
}
fn head(kind: ArrowHead, tip: Pos2, direction: Vec2, length: f32, stroke: Stroke) -> Option<Shape> {
    let base = tip - direction * length;
    let side = Vec2::new(-direction.y, direction.x) * length * 0.5;
    Some(match kind {
        ArrowHead::None => return None,
        ArrowHead::Open => Shape::line(vec![base + side, tip, base - side], stroke),
        ArrowHead::Filled => Shape::convex_polygon(
            vec![base + side, tip, base - side],
            stroke.color,
            Stroke::NONE,
        ),
        ArrowHead::Circle => Shape::circle_filled(tip, length * 0.35, stroke.color),
        ArrowHead::Diamond => Shape::convex_polygon(
            vec![
                tip,
                tip - direction * length * 0.5 + side,
                base,
                tip - direction * length * 0.5 - side,
            ],
            stroke.color,
            Stroke::NONE,
        ),
    })
}
fn trim(kind: ArrowHead, length: f32) -> f32 {
    match kind {
        ArrowHead::Filled | ArrowHead::Diamond => length,
        ArrowHead::Circle => length * 0.35,
        _ => 0.0,
    }
}
struct ArrowParts {
    shaft: [Pos2; 2],
    heads: [Option<Shape>; 2],
}

fn arrow_parts(start: Pos2, end: Pos2, stroke: Stroke, style: StrokeStyle) -> Option<ArrowParts> {
    let vector = end - start;
    if vector.length_sq() <= 0.0 {
        return None;
    }
    let direction = vector.normalized();
    let length = (stroke.width * 4.0).min(vector.length() * 0.35);
    Some(ArrowParts {
        shaft: [
            start + direction * trim(style.start, length),
            end - direction * trim(style.end, length),
        ],
        heads: [
            head(style.start, start, -direction, length, stroke),
            head(style.end, end, direction, length, stroke),
        ],
    })
}

pub(super) fn shapes(
    tool: Tool,
    style: StrokeStyle,
    start: Pos2,
    end: Pos2,
    stroke: Stroke,
) -> Vec<Shape> {
    if tool == Tool::Rectangle {
        return outline(Rect::from_two_pos(start, end), stroke, style);
    }
    let Some(arrow) = arrow_parts(start, end, stroke, style) else {
        return vec![];
    };
    let mut shapes = style.line.shapes(&arrow.shaft, stroke);
    shapes.extend(arrow.heads.into_iter().flatten());
    shapes
}
