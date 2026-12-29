use super::*;
use crate::editor::{MarkStyle, Session, Tool};
use crate::{editor::EditorPlacement, ui::editor::ToolbarLayout};
use std::sync::{Arc, Mutex};

fn annotation_input_rect(ctx: &egui::Context, origin: Pos2) -> Rect {
    ctx.interactive_rects_last_pass()
        .into_iter()
        .filter(|rect| rect.min.distance(origin) < 1.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .unwrap()
}

#[test]
fn active_text_frame_drag_wraps_without_stretching_and_undo_keeps_the_text() {
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let shared = Arc::new(Mutex::new(Session::new(Arc::new(
        egui::ColorImage::filled([400, 240], Color32::WHITE),
    ))));
    let frame = |events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 240.0))),
                ..Default::default()
            },
            |ui| {
                {
                    let mut session = shared.lock().unwrap();
                    if !session.is_active() {
                        session.begin(ui.ctx(), Default::default(), None);
                        session.tool = Tool::Text;
                    }
                }
                crate::ui::editor::attach(ui.ctx(), 7, &shared);
                show(
                    ui,
                    7,
                    &texture,
                    Interaction {
                        focused: true,
                        ..Default::default()
                    },
                    &|_| {},
                    |_| {},
                );
            },
        );
        output.textures_delta.clear();
    };
    let origin = egui::pos2(30.0, 30.0);
    frame(vec![Event::PointerMoved(origin)]);
    frame(vec![pointer(origin, true)]);
    frame(vec![pointer(origin, false)]);
    frame(vec![Event::Text("Hello Hello Hello Hello".into())]);
    frame(vec![]);
    let rect = annotation_input_rect(&ctx, origin);
    let from = rect.right_center();
    let to = egui::pos2(origin.x + 130.0, from.y);
    frame(vec![Event::PointerMoved(from)]);
    frame(vec![pointer(from, true)]);
    frame(vec![Event::PointerMoved(to)]);
    frame(vec![pointer(to, false)]);
    frame(vec![]);
    let mut session = shared.lock().unwrap();
    let mark = session.document.revision().marks[0].clone();
    assert_eq!(mark.text, "Hello Hello Hello Hello");
    assert_eq!(mark.style.font_size, 24.0);
    assert!((mark.bounds(&ctx).width() - 130.0).abs() < 1.0);
    assert!(mark.bounds(&ctx).height() > rect.height());
    session.history(crate::editor::HistoryAction::Undo);
    assert_eq!(
        session.document.revision().marks.len(),
        1,
        "undo restores the box, not the text creation"
    );
    assert!(matches!(
        session.document.revision().marks[0].text_box,
        crate::editor::TextBox::Auto { .. }
    ));
    assert_eq!(session.document.revision().marks[0].text, mark.text);
}

#[test]
fn shift_shape_uses_the_release_event_modifiers_when_shift_is_released_in_the_same_frame() {
    for display in [egui::vec2(200.0, 120.0), egui::vec2(400.0, 180.0)] {
        let ctx = egui::Context::default();
        let texture = texture(&ctx);
        let shared = Arc::new(Mutex::new(Session::new(Arc::new(
            egui::ColorImage::filled([200, 120], Color32::WHITE),
        ))));
        let frame = |mut events: Vec<Event>, modifiers| {
            events.push(Event::ModifiersChanged(modifiers));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, display)),
                    ..Default::default()
                },
                |ui| {
                    {
                        let mut session = shared.lock().unwrap();
                        if !session.is_active() {
                            session.begin(ui.ctx(), Default::default(), None);
                            session.tool = Tool::Rectangle;
                            session.style.stroke.shape = crate::editor::ShapeKind::Ellipse;
                        }
                    }
                    crate::ui::editor::attach(ui.ctx(), 7, &shared);
                    show(
                        ui,
                        7,
                        &texture,
                        Interaction {
                            focused: true,
                            ..Default::default()
                        },
                        &|_| {},
                        |_| {},
                    );
                },
            );
            output.textures_delta.clear();
        };
        let start = egui::pos2(20.0, 20.0);
        let end = egui::pos2(160.0, 100.0);
        frame(vec![Event::PointerMoved(start)], Modifiers::SHIFT);
        frame(
            vec![Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::SHIFT,
            }],
            Modifiers::SHIFT,
        );
        frame(vec![Event::PointerMoved(end)], Modifiers::SHIFT);
        frame(
            vec![Event::PointerButton {
                pos: end,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::SHIFT,
            }],
            Modifiers::NONE,
        );
        let session = shared.lock().unwrap();
        let points = &session.document.revision().marks[0].points;
        assert_eq!(
            (points[1].x - points[0].x).abs(),
            (points[1].y - points[0].y).abs()
        );
        let view = crate::editor::View {
            image: Rect::from_min_size(Pos2::ZERO, display),
            pixels: session.view,
            orientation: Default::default(),
        };
        let rect = view.rect(session.document.revision().marks[0].bounds(&ctx));
        assert!(
            (rect.width() - rect.height()).abs() < 0.01,
            "new circles must remain round after image resizing: {rect:?}"
        );
    }
}

#[test]
fn clicking_rectangle_without_a_valid_drag_never_indexes_a_discarded_preview() {
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let shared = Arc::new(Mutex::new(Session::new(Arc::new(
        egui::ColorImage::filled([200, 120], Color32::WHITE),
    ))));
    let frame = |events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 120.0))),
                ..Default::default()
            },
            |ui| {
                if !shared.lock().unwrap().is_active() {
                    shared
                        .lock()
                        .unwrap()
                        .begin(ui.ctx(), Default::default(), None);
                    shared.lock().unwrap().tool = Tool::Rectangle;
                    crate::ui::editor::attach(ui.ctx(), 7, &shared);
                }
                show(
                    ui,
                    7,
                    &texture,
                    Interaction {
                        focused: true,
                        ..Default::default()
                    },
                    &|_| {},
                    |_| {},
                );
            },
        );
        output.textures_delta.clear();
    };
    let point = egui::pos2(40.0, 35.0);
    for _ in 0..100 {
        frame(vec![Event::PointerMoved(point)]);
        frame(vec![pointer(point, true)]);
        frame(vec![pointer(point, false)]);
    }
    assert!(shared.lock().unwrap().document.revision().marks.is_empty());
}

#[test]
fn selected_arrow_paints_only_two_endpoint_handles_without_a_bounding_rectangle() {
    use crate::editor::{Mark, Selection};
    let ctx = egui::Context::default();
    let shared = Arc::new(Mutex::new(Session::new(Arc::new(
        egui::ColorImage::filled([200, 120], Color32::WHITE),
    ))));
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 120.0))),
            ..Default::default()
        },
        |ui| {
            let mut session = shared.lock().unwrap();
            session.begin(ui.ctx(), Default::default(), None);
            session.document.add(Mark {
                tool: Tool::Arrow,
                points: vec![egui::pos2(30.0, 35.0), egui::pos2(150.0, 85.0)],
                style: MarkStyle {
                    color: Color32::RED,
                    line_width: 4.0,
                    ..Default::default()
                },
                text: String::new(),
                text_box: Default::default(),
                transform: Default::default(),
            });
            session.selected = Some(Selection::Mark(0));
            drop(session);
            crate::ui::editor::paint(ui, 7, &shared, true, true, &|_| {});
        },
    );
    output.textures_delta.clear();
    let rectangles = output
        .shapes
        .iter()
        .filter_map(|shape| {
            if let egui::Shape::Rect(rect) = &shape.shape {
                Some(rect.rect.size())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rectangles
            .iter()
            .filter(|size| (**size - egui::Vec2::splat(8.0)).abs().max_elem() < 0.001)
            .count(),
        2
    );
    assert!(!rectangles.contains(&egui::vec2(120.0, 50.0)));
}

#[test]
fn a_nudge_is_consumed_once_across_canvas_and_toolbar() {
    use crate::editor::{Mark, Selection};
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let shared = Arc::new(Mutex::new(Session::new(Arc::new(
        egui::ColorImage::filled([200, 120], Color32::WHITE),
    ))));
    let mut output = ctx.run_ui(
        egui::RawInput {
            events: vec![Event::Key {
                key: egui::Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ui| {
            {
                let mut session = shared.lock().unwrap();
                session.begin(ui.ctx(), Default::default(), None);
                session.document.add(Mark {
                    tool: Tool::Rectangle,
                    points: vec![egui::pos2(20.0, 20.0), egui::pos2(80.0, 70.0)],
                    style: MarkStyle {
                        color: Color32::RED,
                        line_width: 4.0,
                        ..Default::default()
                    },
                    text: String::new(),
                    text_box: Default::default(),
                    transform: Default::default(),
                });
                session.selected = Some(Selection::Mark(0));
            }
            crate::ui::editor::attach(ui.ctx(), 7, &shared);
            let mut image = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 120.0))),
            );
            show(
                &mut image,
                7,
                &texture,
                Interaction {
                    focused: true,
                    ..Default::default()
                },
                &|_| {},
                |_| panic!("nudge only the object"),
            );
            let mut palette = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
                egui::pos2(0.0, 130.0),
                egui::vec2(440.0, 200.0),
            )));
            crate::ui::editor::toolbar(
                &mut palette,
                7,
                &mut shared.lock().unwrap(),
                ToolbarLayout::FULL,
                None,
                &|_| {},
            );
        },
    );
    output.textures_delta.clear();
    assert_eq!(
        shared.lock().unwrap().document.revision().marks[0].points[0],
        egui::pos2(21.0, 20.0)
    );
}

#[test]
fn toolbar_fits_its_reserved_size_in_both_languages_with_large_fonts() {
    for locale in [crate::i18n::Locale::Chinese, crate::i18n::Locale::English] {
        for font_scale in [1.0, 2.0] {
            let ctx = egui::Context::default();
            crate::i18n::set_locale(&ctx, locale);
            ctx.global_style_mut(|style| {
                for font in style.text_styles.values_mut() {
                    font.size *= font_scale;
                }
            });
            let mut output = ctx.run_ui(Default::default(), |ui| {
                let mut session = Session::new(Arc::new(egui::ColorImage::filled(
                    [200, 120],
                    Color32::WHITE,
                )));
                session.begin(ui.ctx(), Default::default(), None);
                for width in [700.0, 390.0] {
                    let area = Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 240.0));
                    let (layout, size, _) = EditorPlacement::new(area, &[area], 1.0)
                        .unwrap()
                        .toolbar(ui.ctx(), None, None)
                        .expect("all tools fit the available width");
                    let bounds = Rect::from_min_size(Pos2::ZERO, size);
                    for tool in Tool::ALL {
                        session.tool = tool;
                        let mut palette =
                            ui.new_child(egui::UiBuilder::new().max_rect(bounds).disabled());
                        let actual = crate::ui::editor::toolbar(
                            &mut palette,
                            7,
                            &mut session,
                            layout,
                            None,
                            &|_| panic!("disabled toolbar cannot dispatch input"),
                        );
                        assert!(
                            bounds.contains_rect(actual),
                            "{locale:?} {font_scale} {tool:?}: {actual:?} outside {bounds:?}"
                        );
                    }
                }
            });
            output.textures_delta.clear();
        }
    }
}

#[test]
fn editing_keeps_window_geometry_fixed_even_at_edges_or_with_space_pressed() {
    for (point, space, edge) in [
        (egui::pos2(30.0, 30.0), false, false),
        (egui::pos2(199.0, 60.0), false, true),
        (egui::pos2(30.0, 30.0), true, false),
    ] {
        let ctx = egui::Context::default();
        let texture = texture(&ctx);
        let shared = Arc::new(Mutex::new(Session::new(Arc::new(
            egui::ColorImage::filled([200, 120], Color32::WHITE),
        ))));
        let actions = RefCell::new(Vec::new());
        let host = RefCell::new(Vec::new());
        let frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 120.0))),
                    ..Default::default()
                },
                |ui| {
                    if !shared.lock().unwrap().is_active() {
                        shared
                            .lock()
                            .unwrap()
                            .begin(ui.ctx(), Default::default(), None);
                        crate::ui::editor::attach(ui.ctx(), 7, &shared);
                        shared.lock().unwrap().tool = Tool::Rectangle;
                    }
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
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(vec![Event::PointerMoved(point)]);
        let mut press = vec![pointer(point, true)];
        if space {
            press.insert(
                0,
                Event::Key {
                    key: egui::Key::Space,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            );
        }
        let _ = frame(press);
        let end = point + egui::vec2(40.0, 20.0);
        let _ = frame(vec![Event::PointerMoved(end)]);
        let _ = frame(vec![pointer(end, false)]);
        let session = shared.lock().unwrap();
        assert!(session.document.revision().marks.len() <= 1);
        assert!(
            !actions
                .borrow()
                .iter()
                .any(|action| matches!(action, Action::Zoom(..) | Action::Move(..))),
            "editing dispatched window geometry: {:?}",
            actions.borrow()
        );
        assert!(
            !host.borrow().iter().any(|command| matches!(
                command,
                ViewportCommand::StartDrag | ViewportCommand::BeginResize(_)
            )),
            "editing moved the window: {:?}",
            host.borrow()
        );
        let _ = edge;
    }
}

#[test]
fn text_glyphs_keep_their_geometry_when_the_inline_editor_commits() {
    for orientation in [
        crate::pin::Orientation::default(),
        crate::pin::Orientation {
            horizontal: true,
            vertical: false,
        },
        crate::pin::Orientation {
            horizontal: false,
            vertical: true,
        },
        crate::pin::Orientation {
            horizontal: true,
            vertical: true,
        },
    ] {
        for (display, font_size, density, text) in [
            (egui::vec2(200.0, 120.0), 24.0, 1.0, "Text\nline"),
            (egui::vec2(150.0, 90.0), 24.0, 1.0, "Text\nline"),
            (egui::vec2(400.0, 180.0), 24.0, 1.0, "Text\nline"),
            (egui::vec2(100.0, 80.0), 12.0, 2.0, "small"),
            (egui::vec2(160.0, 200.0), 42.0, 1.5, "Big  \n"),
            (egui::vec2(300.0, 180.0), 32.0, 2.0, "文字 hello\n第二行"),
        ] {
            let ctx = egui::Context::default();
            let texture = texture(&ctx);
            let color = Color32::from_rgb(219, 37, 103);
            let window_size = std::cell::Cell::new(display);
            let shared = Arc::new(Mutex::new(Session::new(Arc::new(
                egui::ColorImage::filled([200, 120], Color32::WHITE),
            ))));
            let frame = |events| {
                let mut raw = egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window_size.get())),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(density);
                let mut output = ctx.run_ui(raw, |ui| {
                    {
                        let mut session = shared.lock().unwrap();
                        if !session.is_active() {
                            session.begin(ui.ctx(), orientation, None);
                            session.tool = Tool::Text;
                            session.style.color = color;
                            session.style.font_size = font_size;
                        }
                    }
                    crate::ui::editor::attach(ui.ctx(), 7, &shared);
                    show(
                        ui,
                        7,
                        &texture,
                        Interaction {
                            focused: true,
                            orientation,
                            ..Default::default()
                        },
                        &|_| {},
                        |_| {},
                    );
                });
                output.textures_delta.clear();
                let mut bounds = Rect::NOTHING;
                for primitive in ctx.tessellate(output.shapes, ctx.pixels_per_point()) {
                    if let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive {
                        for vertex in mesh.vertices.iter().filter(|vertex| vertex.color == color) {
                            bounds.extend_with(vertex.pos);
                        }
                    }
                }
                bounds
            };
            let point = display * 0.15;
            let point = egui::pos2(point.x, point.y);
            frame(vec![Event::PointerMoved(point)]);
            frame(vec![pointer(point, true)]);
            frame(vec![pointer(point, false)]);
            frame(vec![Event::Text(text.into())]);
            assert_eq!(
                shared.lock().unwrap().text_edit.as_ref().unwrap().mark.text,
                text
            );
            let editing = frame(vec![]);
            let input_rects = ctx.interactive_rects_last_pass();
            frame(vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            let committed = frame(vec![]);
            let committed_box = {
                let session = shared.lock().unwrap();
                crate::editor::View {
                    image: Rect::from_min_size(Pos2::ZERO, display),
                    pixels: session.view,
                    orientation,
                }
                .rect(session.document.revision().marks[0].bounds(&ctx))
            };
            assert!(
                input_rects.iter().any(|rect| {
                    (rect.min - committed_box.min).length() <= 1.0
                        && (rect.max - committed_box.max).length() <= 1.0
                }),
                "{display:?}: no inline box matches the selection box {committed_box:?}"
            );
            assert!(editing.is_positive() && committed.is_positive());
            assert!(
                (editing.min - committed.min).length() <= 1.0
                    && (editing.max - committed.max).length() <= 1.0,
                "{display:?}: inline {editing:?}, committed {committed:?}"
            );
            let mark = shared.lock().unwrap().document.revision().marks[0].clone();
            shared
                .lock()
                .unwrap()
                .begin_text(&ctx, mark.points[0], Some(0), Default::default());
            let reopened = frame(vec![]);
            assert!(
                (reopened.min - committed.min).length() <= 1.0
                    && (reopened.max - committed.max).length() <= 1.0,
                "reopening text changed the glyph geometry"
            );
            let cursor = mark
                .text_layout()
                .galley(&ctx, text)
                .pos_from_cursor(egui::text::CCursor::new(3_usize))
                .center()
                .to_vec2();
            let cursor = mark.transform.point(mark.text_origin() + cursor);
            let cursor = crate::editor::View {
                image: Rect::from_min_size(Pos2::ZERO, display),
                pixels: shared.lock().unwrap().view,
                orientation,
            }
            .point(cursor);
            frame(vec![Event::PointerMoved(cursor)]);
            frame(vec![pointer(cursor, true)]);
            frame(vec![pointer(cursor, false)]);
            frame(vec![Event::Text("X".into())]);
            let expected = text
                .chars()
                .take(3)
                .chain(['X'])
                .chain(text.chars().skip(3))
                .collect::<String>();
            assert_eq!(
                shared.lock().unwrap().text_edit.as_ref().unwrap().mark.text,
                expected,
                "cursor hit testing must use the displayed glyph advances"
            );
            frame(vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::SHIFT,
            }]);
            let session = shared.lock().unwrap();
            let draft = session
                .text_edit
                .as_ref()
                .expect("Shift+Enter inserts a newline without committing text");
            assert_eq!(
                draft.mark.text.chars().count(),
                expected.chars().count() + 1
            );
            drop(session);
            if orientation == Default::default() && display == egui::vec2(200.0, 120.0) {
                let commit = |pressed| Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                };
                frame(vec![commit(false)]);
                frame(vec![commit(true)]);
                let before_resize = frame(vec![commit(false)]);
                window_size.set(egui::vec2(340.0, 120.0));
                let resized = frame(vec![]);
                assert!(resized.width() > before_resize.width() * 1.6);
                let (view, mark) = {
                    let mut session = shared.lock().unwrap();
                    let view = crate::editor::View {
                        image: Rect::from_min_size(Pos2::ZERO, window_size.get()),
                        pixels: session.view,
                        orientation,
                    };
                    let mark = session.document.revision().marks[0].clone();
                    session.begin_text(&ctx, Pos2::ZERO, Some(0), Default::default());
                    (view, mark)
                };
                frame(vec![]);
                let caret = mark
                    .text_layout()
                    .galley(&ctx, &mark.text)
                    .pos_from_cursor(egui::text::CCursor::new(3))
                    .center()
                    .to_vec2();
                let caret = view.mark_point(&mark, mark.text_origin() + caret);
                frame(vec![Event::PointerMoved(caret)]);
                frame(vec![pointer(caret, true)]);
                frame(vec![pointer(caret, false)]);
                frame(vec![Event::Text(" edited".into())]);
                let editing = frame(vec![]);
                frame(vec![commit(true)]);
                let committed = frame(vec![commit(false)]);
                let session = shared.lock().unwrap();
                assert!(session.text_edit.is_none());
                assert_eq!(
                    session.document.revision().marks[0].text,
                    format!("{} edited{}", &mark.text[..3], &mark.text[3..])
                );
                assert!(editing.is_positive() && committed.is_positive());
                assert!(
                    (editing.min - committed.min).length() <= 1.0
                        && (editing.max - committed.max).length() <= 1.0,
                    "after resizing an existing annotation: inline {editing:?}, committed {committed:?}"
                );
            }
        }
    }
}

#[test]
fn clicking_the_text_tool_opens_an_editor_on_the_image() {
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let shared = Arc::new(Mutex::new(Session::new(Arc::new(
        egui::ColorImage::filled([200, 120], Color32::WHITE),
    ))));
    let frame = |events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 120.0))),
                ..Default::default()
            },
            |ui| {
                if !shared.lock().unwrap().is_active() {
                    shared
                        .lock()
                        .unwrap()
                        .begin(ui.ctx(), Default::default(), None);
                    crate::ui::editor::attach(ui.ctx(), 7, &shared);
                    shared.lock().unwrap().tool = Tool::Text;
                }
                show(
                    ui,
                    7,
                    &texture,
                    Interaction {
                        focused: true,
                        ..Default::default()
                    },
                    &|_| {},
                    |_| {},
                );
            },
        );
        output.textures_delta.clear();
        output
    };
    let point = egui::pos2(40.0, 35.0);
    let _ = frame(vec![Event::PointerMoved(point)]);
    let _ = frame(vec![pointer(point, true)]);
    let _ = frame(vec![pointer(point, false)]);
    assert!(
        ctx.text_edit_focused(),
        "clicking Text must focus an inline text box"
    );
    let input = annotation_input_rect(&ctx, point);
    let hint = crate::i18n::locale(&ctx).text(crate::i18n::Text::TypeHere);
    let placeholder = ctx
        .fonts_mut(|fonts| {
            fonts.layout_no_wrap(hint.into(), egui::FontId::proportional(24.0), Color32::GRAY)
        })
        .size();
    assert!(
        input.width() >= placeholder.x + 12.0 && input.height() >= placeholder.y + 8.0,
        "placeholder needs one line and comfortable padding: {input:?}, {placeholder:?}"
    );
    let preedit = |text: &str| {
        Event::Ime(egui::ImeEvent::Preedit {
            text: text.into(),
            active_range_chars: None,
        })
    };
    let control = |key, pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let _ = frame(vec![preedit("nihao")]);
    let _ = frame(vec![
        control(egui::Key::Enter, true),
        control(egui::Key::Enter, false),
    ]);
    assert!(
        ctx.text_edit_focused(),
        "candidate confirmation must leave the input focused"
    );
    let _ = frame(vec![
        Event::Ime(egui::ImeEvent::Commit("你好".into())),
        control(egui::Key::Enter, true),
        control(egui::Key::Enter, false),
    ]);
    assert!(
        ctx.text_edit_focused(),
        "commit and Enter can arrive in the same frame"
    );
    let _ = frame(vec![preedit("shijie")]);
    let _ = frame(vec![
        control(egui::Key::Escape, true),
        preedit(""),
        control(egui::Key::Escape, false),
    ]);
    assert!(
        ctx.text_edit_focused(),
        "cancelling a candidate must keep the text editor"
    );
    let _ = frame(vec![Event::Text(" hello".into())]);
    assert_eq!(
        shared.lock().unwrap().text_edit.as_ref().unwrap().mark.text,
        "你好 hello"
    );
    let _ = frame(vec![Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    }]);
    let copied = frame(vec![Event::Copy]);
    assert!(
        copied.platform_output.commands.iter().any(
            |command| matches!(command,egui::OutputCommand::CopyText(text) if text=="你好 hello")
        ),
        "text selection keeps the standard text clipboard"
    );
    let _ = frame(vec![Event::Paste("你好 hello".into())]);
    let _ = frame(vec![Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    let mut session = shared.lock().unwrap();
    assert!(session.text_edit.is_none());
    assert_eq!(session.document.revision().marks.len(), 1);
    assert_eq!(session.document.revision().marks[0].text, "你好 hello");
    session.document.undo();
    assert!(
        session.document.revision().marks.is_empty(),
        "typing is one document operation"
    );
}

#[test]
fn text_tool_creates_a_text_box_inside_an_existing_rectangle() {
    use crate::editor::Mark;
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let shared = Arc::new(Mutex::new(Session::new(Arc::new(
        egui::ColorImage::filled([200, 120], Color32::WHITE),
    ))));
    let frame = |events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 120.0))),
                ..Default::default()
            },
            |ui| {
                {
                    let mut session = shared.lock().unwrap();
                    if !session.is_active() {
                        session.begin(ui.ctx(), Default::default(), None);
                        session.document.add(Mark {
                            tool: Tool::Rectangle,
                            points: vec![egui::pos2(20.0, 20.0), egui::pos2(100.0, 80.0)],
                            style: MarkStyle {
                                color: Color32::RED,
                                line_width: 4.0,
                                ..Default::default()
                            },
                            text: String::new(),
                            text_box: Default::default(),
                            transform: Default::default(),
                        });
                        session.select_tool(Tool::Text);
                    }
                }
                crate::ui::editor::attach(ui.ctx(), 7, &shared);
                show(
                    ui,
                    7,
                    &texture,
                    Interaction {
                        focused: true,
                        ..Default::default()
                    },
                    &|_| {},
                    |_| {},
                );
            },
        );
        output.textures_delta.clear();
    };
    let point = egui::pos2(40.0, 35.0);
    frame(vec![Event::PointerMoved(point)]);
    frame(vec![pointer(point, true)]);
    frame(vec![pointer(point, false)]);
    assert!(ctx.text_edit_focused());
    assert!(shared.lock().unwrap().text_edit.is_some());
    assert_eq!(shared.lock().unwrap().document.revision().marks.len(), 1);
}

#[test]
fn escape_cancels_editing_and_never_closes_the_pin() {
    let ctx = egui::Context::default();
    let texture = texture(&ctx);
    let shared = Arc::new(Mutex::new(Session::new(Arc::new(
        egui::ColorImage::filled([200, 120], Color32::WHITE),
    ))));
    let actions = RefCell::new(Vec::new());
    let mut output = ctx.run_ui(Default::default(), |ui| {
        shared
            .lock()
            .unwrap()
            .begin(ui.ctx(), Default::default(), None);
        crate::ui::editor::attach(ui.ctx(), 7, &shared);
    });
    output.textures_delta.clear();
    let mut output = ctx.run_ui(
        egui::RawInput {
            events: vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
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
                |_| {},
            );
        },
    );
    output.textures_delta.clear();
    assert!(actions.borrow().iter().any(|action| matches!(
        action,
        Action::Editor(7, _, crate::ui::editor::Command::Cancel)
    )));
    assert!(
        !actions
            .borrow()
            .iter()
            .any(|action| matches!(action, Action::ClosePin(_) | Action::Escape(_)))
    );
}
