use egui::{Color32, ColorImage, Context, Rect, pos2, vec2};
use snip2pin::{
    editor::{Document, EditorPlacement, Mark, MarkStyle, Session, TextBox, Tool, View},
    pin::Orientation,
};
use std::sync::Arc;

#[test]
fn copied_documents_keep_editable_marks_and_release_on_clipboard_replacement() {
    use snip2pin::{
        pin::{PasteArea, PinBitmap, PinClipboard, PinContent},
        ui,
    };

    let ctx = Context::default();
    let mut source = std::sync::Weak::new();
    let mut clipboard = PinClipboard::default();
    let mut copied = None;
    let mut initial = ctx.run_ui(Default::default(), |ui| {
        let original = Arc::new(ColorImage::filled([160, 100], Color32::TRANSPARENT));
        source = Arc::downgrade(&original);
        let mut content = PinContent::new(PinBitmap::upload(ui.ctx(), 1, original));
        ui::editor::begin(ui.ctx(), 1, &mut content).unwrap();
        ui::editor::get(ui.ctx(), 1)
            .unwrap()
            .lock()
            .unwrap()
            .document
            .add(mark(
                Tool::Rectangle,
                vec![pos2(10.0, 10.0), pos2(100.0, 70.0)],
            ));
        assert!(
            !clipboard
                .copy::<std::convert::Infallible>(None, true, &content, |_| {
                    panic!("cutting an active edit cannot write the image clipboard")
                })
                .unwrap()
        );
        ui::editor::finish(ui.ctx(), 1, &mut content, true);
        let Ok(_) = clipboard.copy(
            Some(Rect::from_min_size(pos2(10.0, 10.0), vec2(160.0, 100.0))),
            false,
            &content,
            |pixels| {
                copied = Some(pixels);
                Ok::<_, std::convert::Infallible>(())
            },
        );
        ui::pin::forget(ui.ctx(), 1);
    });
    initial.textures_delta.clear();
    assert!(
        source.upgrade().is_some(),
        "the current clipboard retains its immutable source"
    );

    let pixels = copied.unwrap();
    let areas = [PasteArea {
        bounds: Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0)),
        pixels_per_unit: 1.0,
        units_per_point: 1.0,
    }];
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let max_edge = ui.input(|input| input.max_texture_side);
        let paste = |clipboard: &mut PinClipboard, id, pixels| {
            clipboard
                .prepare_paste(Ok(pixels), max_edge)
                .unwrap()
                .place(ui.ctx(), id, &areas, 0)
                .unwrap()
        };
        let pasted = paste(&mut clipboard, 2, pixels.clone());
        let mut copy = pasted.content.edits().unwrap().lock().unwrap();
        assert_eq!(copy.document.revision().marks.len(), 1);
        assert!(
            !copy.document.can_undo(),
            "a copy starts its own operation history"
        );
        copy.selected = Some(snip2pin::editor::Selection::Mark(0));
        copy.nudge(vec2(3.0, 4.0));
        assert_eq!(
            paste(&mut clipboard, 3, pixels.clone())
                .content
                .edits()
                .unwrap()
                .lock()
                .unwrap()
                .document
                .revision()
                .marks[0]
                .points[0],
            pos2(10.0, 10.0)
        );
        drop(copy);
        drop(pasted);
        let reshaped = ColorImage::new([100, 160], pixels.pixels().to_vec());
        let prepared = clipboard
            .prepare_paste(Ok(Arc::new(reshaped)), max_edge)
            .unwrap();
        // Host placement failed before it could provide the display areas.
        drop(prepared);
        assert!(
            source.upgrade().is_none(),
            "the mismatched clipboard frees the snapshot even if placement fails"
        );
        let restored = paste(&mut clipboard, 4, pixels.clone());
        assert!(
            restored.content.edits().is_none(),
            "the same bytes with different dimensions invalidated the old snapshot"
        );
        assert_eq!(restored.bounds.center(), areas[0].bounds.center());
    });
    output.textures_delta.clear();
}

#[test]
fn annotations_capture_the_creation_view_and_existing_marks_follow_later_resizing() {
    use snip2pin::editor::{ClipboardAction, Selection, ShapeKind};
    for orientation in [
        Orientation::default(),
        Orientation {
            horizontal: true,
            vertical: true,
        },
    ] {
        let ctx = Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let mut session = Session::new(Arc::new(ColorImage::filled(
                [400, 200],
                Color32::TRANSPARENT,
            )));
            let view = |size| View {
                image: Rect::from_min_size(pos2(-200.0, 60.0), size),
                pixels: Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0)),
                orientation,
            };
            let first = view(vec2(200.0, 200.0));
            session.begin(ui.ctx(), orientation, None);
            session.select_tool(Tool::Rectangle);
            session.style.stroke.shape = ShapeKind::Ellipse;
            session.draw(
                first.pixel(first.image.min + vec2(30.0, 30.0)),
                first.local_to_source(),
            );
            session.drag_to(ui.ctx(), first.pixel(first.image.min + vec2(90.0, 90.0)));
            session.finish_drag(true);
            let original = session.document.revision().marks[0].clone();
            let rect = first.rect(original.bounds(ui.ctx()));
            assert!((rect.size() - vec2(60.0, 60.0)).length() < 0.001);
            let exported = session.finish(ui.ctx(), true).pixels.unwrap();
            assert_eq!(exported.resolution(), [400, 200]);
            assert!(exported.pixels().iter().any(|pixel| pixel.a() > 0));
            let next = view(vec2(400.0, 100.0));
            session.begin(ui.ctx(), orientation, None);
            assert_eq!(
                session.document.render(ui.ctx()).unwrap(),
                exported,
                "entering the editor must not normalize or resample existing marks"
            );
            let resized = next.rect(original.bounds(ui.ctx()));
            assert!((resized.size() - vec2(120.0, 30.0)).length() < 0.001);
            session.draw(
                next.pixel(next.image.min + vec2(150.0, 20.0)),
                next.local_to_source(),
            );
            session.drag_to(ui.ctx(), next.pixel(next.image.min + vec2(210.0, 80.0)));
            session.finish_drag(true);
            let new = session.document.revision().marks[1].clone();
            assert!((next.rect(new.bounds(ui.ctx())).size() - vec2(60.0, 60.0)).length() < 0.001);
            let before = new.bounds(ui.ctx());
            session.nudge(vec2(1.0, -1.0));
            assert!(
                (session.document.revision().marks[1].bounds(ui.ctx()).min
                    - before.min
                    - vec2(1.0, -1.0))
                .length()
                    < 0.001
            );
            session.document.undo();
            session.selected = Some(Selection::Mark(1));
            assert!(session.clipboard(ui.ctx(), ClipboardAction::Copy));
            assert!(session.clipboard(ui.ctx(), ClipboardAction::Paste));
            assert_eq!(
                session.document.revision().marks[2].transform,
                new.transform
            );
            session.document.undo();
            session.document.undo();
            assert_eq!(session.document.revision().marks.len(), 1);
            session.document.redo();
            assert_eq!(
                session.document.revision().marks[1].transform,
                new.transform
            );
        });
        output.textures_delta.clear();
    }
}

#[test]
fn crop_and_objects_move_resize_and_nudge_with_one_undo_per_drag() {
    use snip2pin::editor::{Handle, Selection};
    let ctx = Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let mut session = Session::new(Arc::new(ColorImage::filled([200, 120], Color32::WHITE)));
        session.begin(ui.ctx(), Orientation::default(), None);
        session.draw(pos2(20.0, 20.0), Default::default());
        session.drag_to(ui.ctx(), pos2(140.0, 90.0));
        assert!(session.finish_drag(true));
        let crop = session.document.revision().crop;
        session.transform(ui.ctx(), Selection::Crop, Handle::Move, pos2(50.0, 50.0));
        session.drag_to(ui.ctx(), pos2(55.0, 51.0));
        session.drag_to(ui.ctx(), pos2(60.0, 55.0));
        assert!(session.finish_drag(true));
        assert_eq!(
            session.document.revision().crop,
            crop.translate(vec2(10.0, 5.0))
        );
        session.document.undo();
        assert_eq!(session.document.revision().crop, crop);
        session.transform(ui.ctx(), Selection::Crop, Handle::Resize([1, 1]), crop.max);
        session.drag_to(ui.ctx(), pos2(160.0, 100.0));
        session.finish_drag(true);
        assert_eq!(session.document.revision().crop.max, pos2(160.0, 100.0));
        session.select_tool(Tool::Rectangle);
        session.draw(pos2(40.0, 40.0), Default::default());
        session.drag_to(ui.ctx(), pos2(80.0, 70.0));
        session.finish_drag(true);
        session.transform(
            ui.ctx(),
            Selection::Mark(0),
            Handle::Resize([1, 1]),
            pos2(80.0, 70.0),
        );
        session.drag_to(ui.ctx(), pos2(110.0, 85.0));
        session.finish_drag(true);
        assert_eq!(
            session.document.revision().marks[0].points,
            [pos2(40.0, 40.0), pos2(110.0, 85.0)]
        );
        session.nudge(vec2(1.0, -1.0));
        assert_eq!(
            session.document.revision().marks[0].points[0],
            pos2(41.0, 39.0)
        );
        session.select_tool(Tool::Arrow);
        session.draw(pos2(50.0, 50.0), Default::default());
        session.drag_to(ui.ctx(), pos2(90.0, 70.0));
        session.finish_drag(true);
        session.transform(
            ui.ctx(),
            Selection::Mark(1),
            Handle::Endpoint(1),
            pos2(90.0, 70.0),
        );
        session.drag_to(ui.ctx(), pos2(130.0, 80.0));
        session.finish_drag(true);
        assert_eq!(
            session.document.revision().marks[1].points,
            [pos2(50.0, 50.0), pos2(130.0, 80.0)]
        );
        session.transform(ui.ctx(), Selection::Mark(1), Handle::Move, pos2(90.0, 70.0));
        session.drag_to(ui.ctx(), pos2(120.0, 90.0));
        session.finish_drag(false);
        assert_eq!(
            session.document.revision().marks[1].points[0],
            pos2(50.0, 50.0),
            "interrupted dragging cancels the preview"
        );
    });
    output.textures_delta.clear();
}

fn mark(tool: Tool, points: Vec<egui::Pos2>) -> Mark {
    Mark {
        tool,
        points,
        style: MarkStyle {
            color: Color32::RED,
            line_width: 4.0,
            ..Default::default()
        },
        text: "Hello".into(),
        text_box: TextBox::default(),
        transform: Default::default(),
    }
}

#[test]
fn arrow_style_changes_render_from_source_pixels_and_undo_with_the_object() {
    use snip2pin::editor::{ArrowHead, Handle, HistoryAction, Selection};
    let ctx = Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let mut session = Session::new(Arc::new(ColorImage::filled(
            [160, 100],
            Color32::TRANSPARENT,
        )));
        session
            .document
            .add(mark(Tool::Arrow, vec![pos2(20.0, 50.0), pos2(140.0, 50.0)]));
        let select_arrow = |session: &mut Session| {
            session.transform(ui.ctx(), Selection::Mark(0), Handle::Move, pos2(80.0, 50.0));
            session.finish_drag(false);
        };
        select_arrow(&mut session);
        let open = session.document.render(ui.ctx()).unwrap();
        let mut style = session.style;
        style.stroke.end = ArrowHead::Filled;
        session.apply_style(style, false);
        let filled = session.document.render(ui.ctx()).unwrap();
        assert!(
            filled[(126, 54)].a() > open[(126, 54)].a(),
            "filled arrowhead covers its interior"
        );
        session.history(HistoryAction::Undo);
        assert_eq!(session.document.render(ui.ctx()).unwrap(), open);
        select_arrow(&mut session);
        let mut style = session.style;
        style.stroke.start = ArrowHead::Open;
        style.stroke.end = ArrowHead::Open;
        session.apply_style(style, false);
        let double = session.document.render(ui.ctx()).unwrap();
        assert!(
            double[(29, 45)].a() > open[(29, 45)].a(),
            "double-headed arrow adds a head at its start"
        );
        assert_eq!(double.resolution(), [160, 100]);
    });
    output.textures_delta.clear();
}

#[test]
fn object_clipboard_commits_a_text_draft_before_cut_and_is_released_on_cancel() {
    use snip2pin::editor::ClipboardAction;
    let ctx = Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let mut session = Session::new(Arc::new(ColorImage::filled([160, 100], Color32::WHITE)));
        session.begin(ui.ctx(), Default::default(), None);
        session.begin_text(ui.ctx(), pos2(20.0, 20.0), None, Default::default());
        session.text_edit.as_mut().unwrap().mark.text = "annotation".into();
        assert!(session.clipboard(ui.ctx(), ClipboardAction::Cut));
        assert!(session.text_edit.is_none());
        assert!(session.document.revision().marks.is_empty());
        assert!(session.clipboard(ui.ctx(), ClipboardAction::Paste));
        assert_eq!(session.document.revision().marks[0].text, "annotation");
        assert_eq!(
            session.document.revision().marks[0].points[0],
            pos2(20.0, 20.0)
        );
        session.finish(ui.ctx(), false);
        session.begin(ui.ctx(), Default::default(), None);
        assert!(!session.clipboard(ui.ctx(), ClipboardAction::Paste));
        assert!(session.document.revision().marks.is_empty());
    });
    output.textures_delta.clear();
}

#[test]
fn outline_shapes_and_independent_arrow_heads_export_all_line_patterns() {
    use snip2pin::editor::{ArrowHead, LineStyle, ShapeKind, StrokeStyle};
    let ctx = Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let render = |mark: Mark| {
            let mut doc = Document::new(Arc::new(ColorImage::filled(
                [160, 100],
                Color32::TRANSPARENT,
            )));
            doc.add(mark);
            doc.render(ui.ctx()).unwrap()
        };
        let count =
            |image: &ColorImage| image.pixels().iter().filter(|pixel| pixel.a() > 0).count();
        for shape in ShapeKind::ALL {
            let mut item = mark(Tool::Rectangle, vec![pos2(20.0, 20.0), pos2(140.0, 80.0)]);
            item.style.stroke.shape = shape;
            let solid = render(item.clone());
            assert_eq!(solid.resolution(), [160, 100]);
            let mut patterns = vec![solid.clone()];
            for line in LineStyle::ALL
                .into_iter()
                .filter(|line| *line != LineStyle::Solid)
            {
                item.style.stroke.line = line;
                let patterned = render(item.clone());
                assert_eq!(patterned.resolution(), [160, 100]);
                assert!(count(&patterned) > 0);
                assert!(
                    count(&patterned) < count(&solid),
                    "{shape:?} / {line:?} has gaps"
                );
                assert!(
                    patterns.iter().all(|other| other != &patterned),
                    "{shape:?} / {line:?} is visually distinct"
                );
                patterns.push(patterned);
            }
            if shape != ShapeKind::Rectangle {
                assert_eq!(solid[(21, 21)].a(), 0, "curved corners stay empty");
            }
        }
        for start in ArrowHead::ALL {
            for end in ArrowHead::ALL {
                let mut item = mark(Tool::Arrow, vec![pos2(20.0, 50.0), pos2(140.0, 50.0)]);
                item.style.stroke = StrokeStyle {
                    start,
                    end,
                    ..Default::default()
                };
                let solid = render(item.clone());
                for line in LineStyle::ALL
                    .into_iter()
                    .filter(|line| *line != LineStyle::Solid)
                {
                    item.style.stroke.line = line;
                    let patterned = render(item.clone());
                    assert!(count(&patterned) > 0);
                    assert!(
                        count(&patterned) < count(&solid),
                        "{start:?} / {end:?} / {line:?}"
                    );
                }
                assert_eq!(solid[(0, 0)].a(), 0);
            }
        }
        let mut session = Session::new(Arc::new(ColorImage::filled(
            [160, 100],
            Color32::TRANSPARENT,
        )));
        session.begin(ui.ctx(), Default::default(), None);
        session.document.add(mark(
            Tool::Rectangle,
            vec![pos2(20.0, 20.0), pos2(100.0, 70.0)],
        ));
        for line in LineStyle::ALL {
            session.selected = Some(snip2pin::editor::Selection::Mark(0));
            let chosen = StrokeStyle {
                shape: ShapeKind::RoundedRectangle,
                line,
                start: ArrowHead::Circle,
                end: ArrowHead::Diamond,
            };
            session.apply_style(
                MarkStyle {
                    stroke: chosen,
                    ..session.style
                },
                false,
            );
            assert!(session.clipboard(ui.ctx(), snip2pin::editor::ClipboardAction::Copy));
            assert!(session.clipboard(ui.ctx(), snip2pin::editor::ClipboardAction::Paste));
            assert_eq!(session.document.revision().marks[1].style.stroke, chosen);
            session.document.undo();
            session.document.undo();
            assert_eq!(
                session.document.revision().marks[0].style.stroke,
                StrokeStyle::default()
            );
        }
    });
    output.textures_delta.clear();
}

#[test]
fn crop_uses_source_pixels_and_history_is_transactional() {
    let original = Arc::new(ColorImage::new(
        [7, 5],
        (0..35)
            .map(|n| Color32::from_rgba_unmultiplied(n, 80, 120, 90 + n))
            .collect(),
    ));
    let ctx = Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let mut session = Session::new(original.clone());
        session.begin(ui.ctx(), Orientation::default(), None);
        session
            .document
            .crop(Rect::from_min_max(pos2(1.2, 1.4), pos2(5.1, 3.6)));
        let cropped = session.finish(ui.ctx(), true).pixels.unwrap();
        assert_eq!(cropped.resolution(), [5, 3]);
        assert_eq!(cropped[(0, 0)], original[(1, 1)]);
        assert_eq!(cropped[(4, 2)], original[(5, 3)]);
        session.begin(ui.ctx(), Orientation::default(), None);
        let generation = session.generation;
        session.document.undo();
        session.document.add(mark(Tool::Pen, vec![pos2(2.0, 2.0)]));
        session.finish(ui.ctx(), false);
        assert_eq!(session.document.render(ui.ctx()).unwrap(), cropped);
        session.begin(ui.ctx(), Orientation::default(), None);
        assert_ne!(session.generation, generation);
        session.document.undo();
        assert_eq!(session.document.render(ui.ctx()).unwrap(), original);
        session.document.redo();
        assert_eq!(session.document.render(ui.ctx()).unwrap(), cropped);
    });
    output.textures_delta.clear();
    assert_eq!(Arc::strong_count(&original), 1);
}

#[test]
fn marks_and_text_render_at_source_resolution_and_keep_transparency() {
    for scale in [1.0, 1.5, 2.0] {
        let ctx = Context::default();
        ctx.set_pixels_per_point(scale);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for tool in [Tool::Rectangle, Tool::Arrow, Tool::Pen, Tool::Text] {
                let original = Arc::new(ColorImage::filled([160, 100], Color32::TRANSPARENT));
                let mut doc = Document::new(original.clone());
                let mut annotation = mark(tool, vec![pos2(20.0, 20.0), pos2(100.0, 70.0)]);
                if tool == Tool::Text {
                    annotation.points.truncate(1);
                    annotation.text_box = TextBox::Auto { max_width: 80.0 };
                }
                doc.add(annotation);
                let image = doc.render(ui.ctx()).unwrap();
                assert_eq!(image.resolution(), [160, 100]);
                assert!(image.pixels().iter().any(|pixel| pixel.a() > 0), "{tool:?}");
                assert_eq!(image[(0, 0)], Color32::TRANSPARENT);
                assert_eq!(image[(159, 99)], Color32::TRANSPARENT);
                assert!(
                    original
                        .pixels()
                        .iter()
                        .all(|pixel| *pixel == Color32::TRANSPARENT)
                );
                doc.undo();
                assert_eq!(doc.render(ui.ctx()).unwrap(), original);
            }
        });
        output.textures_delta.clear();
    }
}

#[test]
fn text_export_is_unchanged_when_a_later_mark_adds_glyphs() {
    let export = |add_outside_text| {
        let mut image = None;
        let ctx = Context::default();
        let input = egui::RawInput {
            max_texture_side: Some(1024),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let original = Arc::new(ColorImage::filled([320, 180], Color32::TRANSPARENT));
            let mut doc = Document::new(original);
            doc.add(mark(Tool::Text, vec![pos2(20.0, 20.0)]));
            if add_outside_text {
                let mut outside = mark(Tool::Text, vec![pos2(20.0, 140.0)]);
                outside.style.font_size = 96.0;
                outside.text =
                    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789".into();
                doc.add(outside);
            }
            doc.crop(Rect::from_min_size(pos2(0.0, 0.0), vec2(160.0, 80.0)));
            image = doc.render(ui.ctx());
        });
        output.textures_delta.clear();
        image.unwrap()
    };
    let original = export(false);
    assert!(original.pixels().iter().any(|pixel| pixel.a() > 0));
    assert!(
        export(true) == original,
        "a cropped-out mark must leave the visible glyph pixels unchanged"
    );
}

#[test]
fn mirrored_views_map_crops_and_points_without_resampling() {
    let image = Rect::from_min_size(pos2(-830.0, 125.0), vec2(210.0, 125.0));
    let pixels = Rect::from_min_size(pos2(40.0, 20.0), vec2(840.0, 500.0));
    for horizontal in [false, true] {
        for vertical in [false, true] {
            let view = View {
                image,
                pixels,
                orientation: Orientation {
                    horizontal,
                    vertical,
                },
            };
            for point in [pixels.min, pixels.max, pixels.center(), pos2(300.0, 250.0)] {
                assert!(view.pixel(view.point(point)).distance(point) < 0.001);
            }
            let crop = Rect::from_min_size(pixels.min, pixels.size() / 2.0);
            let visible = view.rect(crop);
            assert_eq!(visible.size(), image.size() / 2.0);
            assert_eq!(
                visible.min,
                image.min
                    + image.size()
                        * vec2(
                            if horizontal { 0.5 } else { 0.0 },
                            if vertical { 0.5 } else { 0.0 }
                        )
            );
        }
    }
}

#[test]
fn fullscreen_editor_keeps_toolbar_and_styles_on_the_image_screen() {
    let current = Rect::from_min_size(pos2(-1440.0, -900.0), vec2(1440.0, 900.0));
    let other = Rect::from_min_size(pos2(0.0, 24.0), vec2(1280.0, 740.0));
    let size = vec2(482.0, 44.0);
    let placement = EditorPlacement::new(current, &[other, current], 1.0).unwrap();
    let point = placement.toolbar_position(size, 8.0, None).unwrap();
    let toolbar = Rect::from_min_size(point, size);
    assert!(
        current.contains_rect(toolbar),
        "toolbar jumped screens: {toolbar:?}"
    );
    assert_eq!(point.y, current.top() + 8.0);
    let popup = Rect::from_min_size(
        placement
            .style_position(toolbar, vec2(240.0, 360.0), 8.0)
            .unwrap(),
        vec2(240.0, 360.0),
    );
    assert!(current.contains_rect(popup));
    assert!(!popup.intersect(toolbar.expand(8.0)).is_positive());
}

#[test]
fn toolbar_stays_whole_outside_images_across_negative_origins_and_edge_positions() {
    let areas = [
        Rect::from_min_size(pos2(-1440.0, -900.0), vec2(1440.0, 900.0)),
        Rect::from_min_size(pos2(0.0, 24.0), vec2(1280.0, 740.0)),
    ];
    let size = vec2(440.0, 160.0);
    for image in [
        Rect::from_min_size(pos2(-1100.0, -890.0), vec2(500.0, 350.0)),
        Rect::from_min_size(pos2(800.0, 500.0), vec2(480.0, 264.0)),
        Rect::from_min_size(pos2(0.0, 24.0), vec2(600.0, 740.0)),
    ] {
        let placement = EditorPlacement::new(image, &areas, 1.0).unwrap();
        let point = placement.toolbar_position(size, 8.0, None).unwrap();
        let palette = Rect::from_min_size(point, size);
        assert!(areas.iter().any(|area| area.contains_rect(palette)));
        assert!(!palette.intersect(image.expand(8.0)).is_positive());
    }
}

#[test]
fn style_popover_avoids_both_image_and_toolbar_in_logical_or_native_units() {
    let area = Rect::from_min_size(pos2(-900.0, -600.0), vec2(1600.0, 1200.0));
    let size = vec2(240.0, 180.0);
    for image in [
        Rect::from_min_size(pos2(-600.0, -580.0), vec2(450.0, 250.0)),
        Rect::from_min_size(pos2(-600.0, 350.0), vec2(450.0, 250.0)),
        Rect::from_min_size(pos2(240.0, -500.0), vec2(450.0, 900.0)),
    ] {
        let placement = EditorPlacement::new(image, &[area], 1.0).unwrap();
        let toolbar = Rect::from_min_size(
            placement
                .toolbar_position(vec2(466.0, 44.0), 8.0, None)
                .unwrap(),
            vec2(466.0, 44.0),
        );
        let point = placement.style_position(toolbar, size, 8.0).unwrap();
        let popup = Rect::from_min_size(point, size);
        assert!(area.contains_rect(popup));
        assert!(!popup.intersect(image.expand(8.0)).is_positive());
        assert!(!popup.intersect(toolbar.expand(8.0)).is_positive());
        for scale in [1.25, 2.0] {
            assert_eq!(
                EditorPlacement::new(image * scale, &[area * scale], scale)
                    .unwrap()
                    .style_position(toolbar, size, 8.0),
                Some(point)
            );
        }
    }
    assert!(
        EditorPlacement::new(area, &[area], 1.0)
            .unwrap()
            .style_position(area, size, 8.0)
            .is_none()
    );
}

#[test]
fn toolbar_drag_stays_on_the_image_screen_and_allows_image_overlap() {
    let areas = [
        Rect::from_min_size(pos2(-1440.0, -900.0), vec2(1440.0, 900.0)),
        Rect::from_min_size(pos2(0.0, 24.0), vec2(1280.0, 740.0)),
    ];
    let image = Rect::from_min_size(pos2(100.0, 200.0), vec2(600.0, 400.0));
    let placement = EditorPlacement::new(image, &areas, 1.0).unwrap();
    let size = vec2(482.0, 44.0);
    for requested in [
        pos2(-5000.0, -5000.0),
        pos2(5000.0, 5000.0),
        image.center(),
        pos2(110.0, 650.0),
        pos2(-1300.0, -700.0),
    ] {
        let position = placement
            .toolbar_position(size, 8.0, Some(requested))
            .unwrap();
        let toolbar = Rect::from_min_size(position, size);
        assert!(areas[1].contains_rect(toolbar));
    }
    let position = pos2(110.0, 650.0);
    assert_eq!(placement.constrain_toolbar(size, position), Some(position));
    let position = pos2(110.0, 220.0);
    assert!(image.contains_rect(Rect::from_min_size(position, size)));
    assert_eq!(placement.constrain_toolbar(size, position), Some(position));
}

#[test]
fn editor_uses_largest_image_overlap_before_checking_whether_controls_fit() {
    let left = Rect::from_min_size(pos2(-1600.0, 24.0), vec2(1600.0, 876.0));
    let right = Rect::from_min_size(pos2(0.0, 24.0), vec2(1280.0, 876.0));
    let size = vec2(482.0, 44.0);
    for areas in [[left, right], [right, left]] {
        for (image, expected) in [
            (
                Rect::from_min_max(pos2(-1400.0, 100.0), pos2(300.0, 800.0)),
                left,
            ),
            (
                Rect::from_min_max(pos2(-200.0, 100.0), pos2(1200.0, 800.0)),
                right,
            ),
            (
                Rect::from_min_size(pos2(-1800.0, -500.0), vec2(100.0, 100.0)),
                left,
            ),
        ] {
            let placement = EditorPlacement::new(image, &areas, 1.0).unwrap();
            let point = placement.toolbar_position(size, 8.0, None).unwrap();
            assert!(expected.contains_rect(Rect::from_min_size(point, size)));
            let point = placement
                .constrain_toolbar(size, pos2(5000.0, 5000.0))
                .unwrap();
            assert!(expected.contains_rect(Rect::from_min_size(point, size)));
        }
    }
    let tiny = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 500.0));
    let placement = EditorPlacement::new(tiny, &[tiny, left], 1.0).unwrap();
    assert!(placement.toolbar_position(size, 8.0, None).is_none());
    assert!(placement.constrain_toolbar(size, left.min).is_none());
}
