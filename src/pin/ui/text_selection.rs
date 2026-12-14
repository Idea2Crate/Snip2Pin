use egui::{Context, Id, Pos2, Rect, Response, Tooltip, Ui, emath::RectTransform};
use std::sync::{Arc, Weak};

use super::Interaction;
use crate::{
    i18n::{self, Text},
    pin::{
        ImageText, ImageTextSelection, OcrError, Orientation, PinBitmap, PinClipboard, TextCursor,
        TextRecognition,
    },
    ui::pointer::touch_cancelled,
};

#[derive(Clone)]
struct Selection {
    source: Weak<ImageText>,
    range: Option<(TextCursor, TextCursor)>,
    dragging: bool,
    clicks: u8,
}

#[derive(Clone)]
enum PinText {
    Running,
    ModelMissing,
    Ready(Selection),
}

fn key(id: u64) -> Id {
    Id::unique(("pin-text-selection", id))
}

/// Publish OCR status to the pin viewport without retaining the recognized text.
pub fn publish_image_text(ctx: &Context, id: u64, bitmap: &PinBitmap) -> bool {
    let current = match bitmap.recognition() {
        TextRecognition::Running => Some(PinText::Running),
        TextRecognition::Failed(OcrError::ModelMissing) => Some(PinText::ModelMissing),
        TextRecognition::Ready(text) => Some(PinText::Ready(Selection {
            source: Arc::downgrade(&text),
            range: None,
            dragging: false,
            clicks: 0,
        })),
        _ => None,
    };
    ctx.data_mut(|data| {
        let key = key(id);
        match (data.get_temp::<PinText>(key), &current) {
            (None, None)
            | (Some(PinText::Running), Some(PinText::Running))
            | (Some(PinText::ModelMissing), Some(PinText::ModelMissing)) => return false,
            (Some(PinText::Ready(previous)), Some(PinText::Ready(current)))
                if previous.source.ptr_eq(&current.source) =>
            {
                return false;
            }
            _ => {}
        }
        if let Some(current) = current {
            data.insert_temp(key, current);
        } else {
            data.remove::<PinText>(key);
        }
        true
    })
}

fn read_selection(ctx: &Context, id: u64) -> Option<Selection> {
    match ctx.data(|data| data.get_temp::<PinText>(key(id))) {
        Some(PinText::Ready(selection)) => Some(selection),
        _ => None,
    }
}

pub fn retry_image_text(ctx: &Context, id: u64, bitmap: &PinBitmap) {
    if !crate::ui::editor::active(ctx, id) && bitmap.retry_recognition() {
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

/// Copy only while the pin still displays the recognized text. A failed write
/// leaves the clipboard's image metadata intact.
pub fn copy_image_text<E>(
    ctx: &Context,
    id: u64,
    bitmap: &PinBitmap,
    selection: Option<&ImageTextSelection>,
    clipboard: &mut PinClipboard,
    write: impl FnOnce(String) -> Result<(), E>,
) -> Result<bool, E> {
    let Some(text) = text_to_copy(ctx, id, bitmap, selection) else {
        return Ok(false);
    };
    clipboard.copy_text(text, write)?;
    Ok(true)
}

fn text_to_copy(
    ctx: &Context,
    id: u64,
    bitmap: &PinBitmap,
    selection: Option<&ImageTextSelection>,
) -> Option<String> {
    if crate::ui::editor::active(ctx, id) {
        return None;
    }
    let displayed = read_selection(ctx, id)?;
    let recognition = bitmap.recognition();
    let current = recognition
        .text()
        .filter(|current| std::ptr::eq(Arc::as_ptr(current), displayed.source.as_ptr()))?;
    match selection {
        Some(selection) => selection.copy_from(current),
        None => Some(current.all_text()),
    }
}

pub(super) fn forget(ctx: &Context, id: u64) {
    ctx.data_mut(|data| data.remove::<PinText>(key(id)));
}

pub(super) fn clear(ctx: &Context, id: u64) {
    ctx.data_mut(|data| {
        if let Some(PinText::Ready(mut selection)) = data.get_temp::<PinText>(key(id)) {
            selection.range = None;
            selection.dragging = false;
            selection.clicks = 0;
            data.insert_temp(key(id), PinText::Ready(selection));
        }
    });
}

pub(super) fn copy(ctx: &Context, id: u64) -> Option<ImageTextSelection> {
    let selection = read_selection(ctx, id)?;
    let (anchor, head) = selection.range?;
    ImageTextSelection::new(selection.source, anchor, head)
}

pub(super) fn interact(
    response: &Response,
    id: u64,
    interaction: Interaction,
    enabled: bool,
    selection_presses: [Option<Pos2>; 3],
    hover: Option<Pos2>,
) -> bool {
    let ctx = &response.ctx;
    if !enabled {
        clear(ctx, id);
        return false;
    }
    let mut selection = match ctx.data(|data| data.get_temp::<PinText>(key(id))) {
        Some(PinText::Ready(selection)) => selection,
        Some(PinText::Running) if hover.is_some() => {
            ctx.set_cursor_icon(egui::CursorIcon::Progress);
            return false;
        }
        Some(PinText::ModelMissing)
            if hover.is_some() && !ctx.input(|input| input.pointer.any_down()) =>
        {
            Tooltip::for_enabled(response).at_pointer().show(|ui| {
                super::super::tooltip(ui, i18n::locale(ctx).text(Text::ImageTextModelMissing));
            });
            return false;
        }
        _ => return false,
    };
    let Some(text) = selection.source.upgrade() else {
        return false;
    };
    let to_image = RectTransform::from_to(response.rect, interaction.orientation.uv());
    if hover.is_some_and(|point| text.hit(to_image * point)) {
        ctx.set_cursor_icon(egui::CursorIcon::Text);
        if !interaction.locked
            && !ctx.input(|input| input.modifiers.alt || input.pointer.any_down())
        {
            Tooltip::for_enabled(response).at_pointer().show(|ui| {
                let modifier = if ctx.os().is_mac() { "Option" } else { "Alt" };
                let message = Text::SelectImageTextHint
                    .with(modifier)
                    .render(i18n::locale(ctx));
                super::super::tooltip(ui, &message);
            });
        }
    }
    if ctx.current_pass_index() != 0 {
        return selection.dragging;
    }
    if ctx.input(|input| input.pointer.primary_pressed()) {
        let text_press = |point: Pos2| text.hit(to_image * point);
        selection.range = selection_presses[0]
            .filter(|point| text_press(*point))
            .map(|point| to_image * point)
            .and_then(|point| text.cursor(point))
            .map(|cursor| (cursor, cursor));
        selection.dragging = selection.range.is_some();
        // Several browser clicks may arrive together before the UI frame.
        let recent_presses = selection_presses
            .into_iter()
            .take_while(|point| point.is_some_and(text_press))
            .count() as u8;
        selection.clicks = if recent_presses == 0 {
            0
        } else {
            (selection.clicks + recent_presses).min(3)
        };
    }
    let claimed = selection.dragging;
    if claimed {
        if ctx.input(touch_cancelled) {
            clear(ctx, id);
            ctx.stop_dragging();
            return true;
        }
        let (pointer, down, click_count) = ctx.input(|input| {
            let pointer = &input.pointer;
            let primary = egui::PointerButton::Primary;
            let clicks = if pointer.button_triple_clicked(primary) {
                3
            } else if pointer.button_double_clicked(primary) {
                2
            } else {
                u8::from(pointer.primary_clicked())
            };
            (pointer.interact_pos(), pointer.primary_down(), clicks)
        });
        if !down {
            // Only presses that began a text selection may count toward the
            // gesture, even if egui also counted nearby window clicks.
            selection.clicks = click_count.min(selection.clicks);
        }
        if let Some((anchor, _)) = selection.range
            && let Some(point) = pointer.map(|point| to_image * point)
        {
            selection.range = if !down && selection.clicks == 3 && text.hit(point) {
                text.line_at(point)
            } else if !down && selection.clicks == 2 && text.hit(point) {
                text.word_at(point)
            } else {
                text.cursor(point).map(|head| (anchor, head))
            };
        }
        selection.dragging = down;
        ctx.set_cursor_icon(egui::CursorIcon::Text);
    }
    ctx.data_mut(|data| data.insert_temp(key(id), PinText::Ready(selection)));
    claimed
}

pub(super) fn paint(ui: &Ui, id: u64, bounds: Rect, orientation: Orientation) {
    let Some(Selection {
        source,
        range: Some((anchor, head)),
        ..
    }) = read_selection(ui.ctx(), id)
    else {
        return;
    };
    let Some(text) = source.upgrade() else {
        return;
    };
    let to_window = RectTransform::from_to(orientation.uv(), bounds);
    let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.55);
    for rect in text.selection_bounds(anchor, head) {
        let rect = Rect::from_two_pos(to_window * rect.min, to_window * rect.max);
        ui.painter().rect_filled(rect.intersect(bounds), 0, fill);
    }
}
