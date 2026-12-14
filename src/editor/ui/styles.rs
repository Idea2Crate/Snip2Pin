//! Style controls shared across editor viewports.
use super::*;
use crate::{
    editor::{MarkStyle, Selection},
    ui::pointer::touch_cancelled,
};
use egui::{Color32, Pos2, Vec2};

const PANEL_WIDTH: f32 = 240.0;
const PANEL_MARGIN: i8 = 12;
const SWATCH_SIZE: f32 = 24.0;
const COLORS: [Color32; 8] = [
    Color32::from_rgb(24, 24, 27),
    Color32::from_rgb(250, 250, 250),
    Color32::from_rgb(244, 63, 94),
    Color32::from_rgb(245, 158, 11),
    Color32::from_rgb(16, 185, 129),
    Color32::from_rgb(14, 165, 233),
    Color32::from_rgb(59, 130, 246),
    Color32::from_rgb(139, 92, 246),
];

#[derive(Clone)]
struct ColorInput {
    text: String,
    applied: Color32,
}
fn color_key(id: u64) -> egui::Id {
    egui::Id::unique(("editor-color-hex", id))
}
pub(super) fn forget(ctx: &egui::Context, id: u64) {
    let key = color_key(id);
    ctx.data_mut(|data| data.remove::<ColorInput>(key));
    crate::ui::forget_text_input(ctx, key);
}
pub fn close_style(ctx: &egui::Context, id: u64, session: &mut Session) {
    if !session.style_open {
        return;
    }
    session.style_open = false;
    if session.style_dragging() {
        session.finish_drag(false);
    }
    forget(ctx, id);
}

fn color_input(ui: &mut egui::Ui, id: u64, color: &mut Color32) {
    let key = color_key(id);
    let format = |color: Color32| format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b());
    let mut state = ui
        .ctx()
        .data(|data| data.get_temp::<ColorInput>(key))
        .unwrap_or_else(|| ColorInput {
            text: format(*color),
            applied: *color,
        });
    if state.applied != *color {
        state.text = format(*color);
        state.applied = *color;
    }
    let field_key = if ui.is_enabled() {
        key
    } else {
        ui.scope_id().with("color-measure")
    };
    let response = ui.add(
        egui::TextEdit::singleline(&mut state.text)
            .id(field_key)
            .font(egui::TextStyle::Monospace)
            .desired_width(80.0)
            .char_limit(7)
            .hint_text("#RRGGBB"),
    );
    let label = i18n::locale(ui.ctx()).text(Text::HexColor);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), label));
    if response.changed() {
        let hex = state.text.trim().trim_start_matches('#');
        if hex.len() == 6
            && let Ok(value) = u32::from_str_radix(hex, 16)
        {
            *color = Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8);
            state.applied = *color;
        }
    }
    if response.lost_focus() {
        state.text = format(*color);
    }
    if ui.is_enabled() {
        ui.ctx().data_mut(|data| data.insert_temp(key, state));
    }
}

fn style_tool(session: &Session) -> Tool {
    let selected = match session.selected {
        Some(Selection::Mark(index)) => session.document.revision().marks.get(index),
        _ => None,
    };
    session
        .text_edit
        .as_ref()
        .map(|draft| draft.mark.tool)
        .or_else(|| selected.map(|mark| mark.tool))
        .unwrap_or(session.tool)
}

pub fn style_panel(ui: &mut egui::Ui, id: u64, session: &mut Session, events: &dyn Fn(PinAction)) {
    if MenuInput::blocks_input(ui.ctx()) {
        ui.disable();
    }
    shortcuts(ui, id, session, events);
    if session.style_open
        && ui.is_enabled()
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        close_style(ui.ctx(), id, session);
        emit(id, session, Command::Changed, events);
    }
    if !session.style_open {
        return;
    }
    let mut values = session.style;
    let slider = draw_panel(ui, id, style_tool(session), &mut values).inner;
    if !ui.is_enabled() {
        return;
    }
    let primary = egui::PointerButton::Primary;
    let interrupted = ui.input(|input| !input.focused || touch_cancelled(input));
    let dragging = !interrupted && slider.dragged_by(primary);
    let released = !interrupted && slider.drag_stopped_by(primary);
    let changed = values != session.style;
    if changed {
        session.apply_style(values, dragging || released || session.style_dragging());
    }
    let finished = session.style_dragging() && !dragging;
    if finished {
        session.finish_drag(released);
    }
    if changed || finished {
        emit(id, session, Command::Changed, events);
    }
}

fn draw_panel(
    ui: &mut egui::Ui,
    id: u64,
    tool: Tool,
    values: &mut MarkStyle,
) -> egui::InnerResponse<egui::Response> {
    let locale = i18n::locale(ui.ctx());
    let text = tool == Tool::Text;
    egui::Frame::new()
        .fill(ui.visuals().panel_fill)
        .stroke(ui.visuals().window_stroke)
        .corner_radius(10)
        .inner_margin(PANEL_MARGIN)
        .show(ui, |ui| {
            ui.set_width(
                PANEL_WIDTH
                    - f32::from(PANEL_MARGIN) * 2.0
                    - ui.visuals().window_stroke.width * 2.0,
            );
            ui.horizontal(|ui| {
                ui.label(locale.text(Text::MarkColor));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    color_input(ui, id, &mut values.color);
                });
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for color in COLORS {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::splat(SWATCH_SIZE), egui::Sense::click());
                    ui.painter().rect(
                        rect.shrink(3.0),
                        4,
                        color,
                        ui.visuals().widgets.noninteractive.bg_stroke,
                        egui::StrokeKind::Inside,
                    );
                    if color == values.color {
                        ui.painter().rect_stroke(
                            rect,
                            6,
                            egui::Stroke::new(1.5, ui.visuals().selection.stroke.color),
                            egui::StrokeKind::Inside,
                        );
                        let luminance = f32::from(color.r()) * 0.2126
                            + f32::from(color.g()) * 0.7152
                            + f32::from(color.b()) * 0.0722;
                        let ink = if luminance > 160.0 {
                            Color32::from_rgb(24, 24, 27)
                        } else {
                            Color32::WHITE
                        };
                        let p = rect.center();
                        ui.painter().add(egui::Shape::line(
                            vec![
                                p + egui::vec2(-4.0, 0.0),
                                p + egui::vec2(-1.0, 3.0),
                                p + egui::vec2(5.0, -4.0),
                            ],
                            egui::Stroke::new(1.5, ink),
                        ));
                    }
                    let label = format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Button,
                            response.enabled(),
                            color == values.color,
                            &label,
                        )
                    });
                    if response.clicked() {
                        values.color = color;
                    }
                    response.on_hover_text(label);
                }
            });
            ui.add_space(GAP);
            let label = locale.text(if text {
                Text::FontSize
            } else {
                Text::LineWidth
            });
            let label = ui.label(label);
            let value = if text {
                &mut values.font_size
            } else {
                &mut values.line_width
            };
            let slider = ui
                .add(
                    egui::Slider::new(value, if text { 8.0..=144.0 } else { 1.0..=32.0 })
                        .integer()
                        .suffix(" px"),
                )
                .labelled_by(label.id);
            if tool == Tool::Rectangle {
                ui.add_space(GAP);
                ui.label(locale.text(Text::ShapeTool));
                ui.horizontal(|ui| {
                    for shape in crate::editor::ShapeKind::ALL {
                        if icon_button(
                            ui,
                            BUTTON_SIZE,
                            icons::Icon::Shape(shape),
                            locale.text(shape.text()),
                            "",
                            Some(values.stroke.shape == shape),
                            true,
                        )
                        .clicked()
                        {
                            values.stroke.shape = shape;
                        }
                    }
                });
            }
            if matches!(tool, Tool::Rectangle | Tool::Arrow) {
                ui.add_space(GAP);
                ui.label(locale.text(Text::LineStyle));
                ui.horizontal(|ui| {
                    for line in crate::editor::LineStyle::ALL {
                        if icon_button(
                            ui,
                            BUTTON_SIZE,
                            icons::Icon::Line(line),
                            locale.text(line.text()),
                            "",
                            Some(values.stroke.line == line),
                            true,
                        )
                        .clicked()
                        {
                            values.stroke.line = line;
                        }
                    }
                });
            }
            if tool == Tool::Arrow {
                for start in [true, false] {
                    ui.add_space(GAP);
                    let side = locale.text(if start {
                        Text::StartHead
                    } else {
                        Text::EndHead
                    });
                    ui.label(side);
                    ui.horizontal(|ui| {
                        for style in crate::editor::ArrowHead::ALL {
                            let current = if start {
                                values.stroke.start
                            } else {
                                values.stroke.end
                            };
                            if icon_button(
                                ui,
                                BUTTON_SIZE,
                                icons::Icon::ArrowHead(style, start),
                                &format!("{side} · {}", locale.text(style.text())),
                                "",
                                Some(current == style),
                                true,
                            )
                            .clicked()
                            {
                                if start {
                                    values.stroke.start = style;
                                } else {
                                    values.stroke.end = style;
                                }
                            }
                        }
                    });
                }
            }
            slider
        })
}

pub(super) fn style_size(ctx: &egui::Context, id: u64, session: &Session) -> Option<Vec2> {
    if !session.is_active() || !session.style_open {
        return None;
    }
    let mut ui = egui::Ui::new(
        ctx.clone(),
        egui::Id::unique(("editor-style-measure", id)),
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(PANEL_WIDTH, f32::INFINITY),
            ))
            .disabled()
            .invisible(),
    );
    let mut values = session.style;
    let panel = draw_panel(&mut ui, id, style_tool(session), &mut values);
    Some(panel.response.rect.size().ceil())
}
