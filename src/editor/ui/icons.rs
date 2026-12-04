//! Small stroked toolbar glyphs, drawn in the same coordinate system as the lock icon.
use crate::editor::Tool;
use egui::{Color32, Painter, Rect, Shape, Stroke, StrokeKind};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Icon {
    Tool(Tool),
    Style,
    ArrowHead(crate::editor::ArrowHead, bool),
    Shape(crate::editor::ShapeKind),
    Line(crate::editor::LineStyle),
    Undo,
    Redo,
    Cancel,
    Done,
}

pub(super) fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    const SIZE: f32 = 18.0;
    const LINE_INSET: f32 = 4.0;
    let origin = rect.center() - egui::Vec2::splat(SIZE / 2.0);
    let p = |x, y| origin + egui::vec2(x, y) * (SIZE / 24.0);
    let stroke = Stroke::new(1.4, color);
    let line = |points: &[[f32; 2]]| {
        painter.add(Shape::line(
            points.iter().map(|[x, y]| p(*x, *y)).collect(),
            stroke,
        ));
    };
    let box_at = |a: [f32; 2], b: [f32; 2]| {
        painter.rect_stroke(
            Rect::from_min_max(p(a[0], a[1]), p(b[0], b[1])),
            1,
            stroke,
            StrokeKind::Middle,
        );
    };
    match icon {
        Icon::Tool(Tool::Select) => line(&[[4., 3.], [9., 21.], [12., 14.], [20., 11.], [4., 3.]]),
        Icon::Tool(Tool::Crop) => {
            line(&[[6., 2.], [6., 18.], [22., 18.]]);
            line(&[[2., 6.], [18., 6.], [18., 22.]]);
        }
        Icon::Tool(Tool::Arrow) => {
            line(&[[4., 20.], [20., 4.]]);
            line(&[[9., 4.], [20., 4.], [20., 15.]]);
        }
        Icon::Tool(Tool::Rectangle) => box_at([4., 4.], [20., 20.]),
        Icon::Tool(Tool::Pen) => {
            line(&[
                [4., 16.],
                [16., 4.],
                [20., 8.],
                [8., 20.],
                [3., 21.],
                [4., 16.],
                [8., 20.],
            ]);
            line(&[[13., 7.], [17., 11.]]);
        }
        Icon::Tool(Tool::Text) => {
            line(&[[4., 7.], [4., 4.], [20., 4.], [20., 7.]]);
            line(&[[12., 4.], [12., 21.]]);
            line(&[[8., 21.], [16., 21.]]);
        }
        Icon::Style => {
            for (y, x) in [(5., 8.), (11., 16.), (17., 10.)] {
                line(&[[3., y], [21., y]]);
                painter.circle_filled(p(x, y), 2.5, color);
            }
        }
        Icon::ArrowHead(head, start) => {
            use crate::editor::ArrowHead;
            let point = |x, y| p(if start { 24.0 - x } else { x }, y);
            painter.line_segment([point(3.0, 12.0), point(21.0, 12.0)], stroke);
            match head {
                ArrowHead::None => {}
                ArrowHead::Open => {
                    painter.add(Shape::line(
                        vec![point(15., 6.), point(21., 12.), point(15., 18.)],
                        stroke,
                    ));
                }
                ArrowHead::Filled => {
                    painter.add(Shape::convex_polygon(
                        vec![point(14., 6.), point(21., 12.), point(14., 18.)],
                        color,
                        Stroke::NONE,
                    ));
                }
                ArrowHead::Circle => {
                    painter.circle_filled(point(18., 12.), 3.5, color);
                }
                ArrowHead::Diamond => {
                    painter.add(Shape::convex_polygon(
                        vec![
                            point(21., 12.),
                            point(17., 8.),
                            point(13., 12.),
                            point(17., 16.),
                        ],
                        color,
                        Stroke::NONE,
                    ));
                }
            }
        }
        Icon::Shape(shape) => {
            use crate::editor::ShapeKind;
            let rect = Rect::from_min_max(p(3., 5.), p(21., 19.));
            if shape == ShapeKind::Ellipse {
                painter.add(Shape::ellipse_stroke(
                    rect.center(),
                    rect.size() / 2.0,
                    stroke,
                ));
            } else {
                painter.rect_stroke(
                    rect,
                    if shape == ShapeKind::RoundedRectangle {
                        4
                    } else {
                        0
                    },
                    stroke,
                    StrokeKind::Middle,
                );
            }
        }
        Icon::Line(style) => {
            let sample = rect.shrink(LINE_INSET);
            painter.extend(style.shapes(&[sample.left_center(), sample.right_center()], stroke));
        }
        Icon::Undo | Icon::Redo => {
            let flip = icon == Icon::Redo;
            let path: Vec<_> = [[8., 6.], [3., 11.], [8., 16.]]
                .into_iter()
                .map(|[x, y]| [if flip { 24. - x } else { x }, y])
                .collect();
            line(&path);
            let curve: Vec<_> = [
                [3., 11.],
                [15., 11.],
                [19., 13.],
                [20., 16.],
                [18., 20.],
                [13., 21.],
            ]
            .into_iter()
            .map(|[x, y]| [if flip { 24. - x } else { x }, y])
            .collect();
            line(&curve);
        }
        Icon::Cancel => {
            line(&[[6., 6.], [18., 18.]]);
            line(&[[18., 6.], [6., 18.]]);
        }
        Icon::Done => line(&[[4., 12.], [9., 17.], [20., 6.]]),
    }
}
