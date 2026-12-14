//! Shared editor controls. Egui owns text editing, focus and pointer capture.
use super::pin::{Action as PinAction, MenuInput};
use super::tooltip::HoverHint;
use crate::{
    editor::{EditorPlacement, Session, Tool},
    i18n::{self, Message, Text},
    pin::{PinContent, Zoom},
};
use egui::{self, Key, Rect};
use std::sync::{Arc, Mutex, Weak};
mod canvas;
mod drag;
mod icons;
mod painting;
mod styles;
mod text_frame;
pub(crate) use canvas::paint;
pub use drag::ToolbarPlacement;
pub use painting::install as install_annotation_painting;
pub use styles::{close_style, style_panel};

pub const EDITOR_WINDOW_TITLE: &str = "Snip2Pin · Editor";
pub const EDITOR_STYLE_WINDOW_TITLE: &str = "Snip2Pin · Style";

const GAP: f32 = 8.0;
const BUTTON_SIZE: f32 = 32.0;
const TOOLBAR_HANDLE_WIDTH: f32 = 12.0;
const HANDLE_SIZE: f32 = 8.0;
const RESIZE_AXES: [[i8; 2]; 8] = [
    [-1, -1],
    [0, -1],
    [1, -1],
    [-1, 0],
    [1, 0],
    [-1, 1],
    [0, 1],
    [1, 1],
];
const BUTTON_GAP: f32 = 3.0;
const TOOLBAR_MARGIN: i8 = 5;
const NUDGE_PIXELS: f32 = 1.0;
const FAST_NUDGE_PIXELS: f32 = 10.0;
const UNDO: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Z);
const REDO: egui::KeyboardShortcut = egui::KeyboardShortcut::new(
    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
    Key::Z,
);

fn resize_anchor(rect: Rect, [x, y]: [i8; 2]) -> egui::Pos2 {
    rect.min + rect.size() * egui::vec2(f32::from(x + 1) / 2.0, f32::from(y + 1) / 2.0)
}

#[derive(Clone, Copy)]
pub struct ToolbarLayout {
    button_width: f32,
    gap: f32,
    margin: i8,
    divider_width: f32,
}

impl ToolbarLayout {
    pub const FULL: Self = Self {
        button_width: BUTTON_SIZE,
        gap: BUTTON_GAP,
        margin: TOOLBAR_MARGIN,
        divider_width: 9.0,
    };
    const COMPACT: Self = Self {
        button_width: 30.0,
        gap: 0.0,
        margin: 3,
        divider_width: 3.0,
    };

    fn frame(self, style: &egui::Style) -> egui::Frame {
        egui::Frame::new()
            .fill(style.visuals.panel_fill)
            .stroke(style.visuals.window_stroke)
            .corner_radius(10)
            .inner_margin(self.margin)
    }

    pub fn size(self, ctx: &egui::Context) -> egui::Vec2 {
        // Style, undo, redo, cancel and done follow the tool buttons.
        let buttons = (Tool::ALL.len() + 5) as f32;
        let dividers = 3.0;
        let width = TOOLBAR_HANDLE_WIDTH
            + buttons * self.button_width
            + dividers * self.divider_width
            + (buttons + dividers) * self.gap;
        let style = ctx.global_style();
        let height = BUTTON_SIZE.max(style.spacing.interact_size.y);
        (egui::vec2(width, height) + self.frame(&style).total_margin().sum()).ceil()
    }
}

impl EditorPlacement {
    /// Return the toolbar layout, size and origin in UI points.
    pub fn toolbar(
        self,
        ctx: &egui::Context,
        preferred: Option<egui::Pos2>,
        observed_size: Option<egui::Vec2>,
    ) -> Option<(ToolbarLayout, egui::Vec2, egui::Pos2)> {
        let place = |size| self.toolbar_position(size, GAP, preferred);
        [ToolbarLayout::FULL, ToolbarLayout::COMPACT]
            .into_iter()
            .find_map(|layout| {
                let size = layout.size(ctx);
                let origin = place(size)?;
                // A host may still report the previous size after a layout change.
                let observed = observed_size.and_then(|observed| place(observed.max(size)));
                Some((layout, size, observed.unwrap_or(origin)))
            })
    }
}

/// Place the open style panel, or dismiss it when it can no longer be shown.
pub fn place_style_panel(
    ctx: &egui::Context,
    id: u64,
    session: &mut Session,
    toolbar: Option<(EditorPlacement, Rect)>,
) -> Option<(egui::Pos2, egui::Vec2)> {
    let placement = toolbar.and_then(|(editor, toolbar)| {
        let size = styles::style_size(ctx, id, session)?;
        Some((editor.style_position(toolbar, size, GAP)?, size))
    });
    if placement.is_none() && session.style_open {
        close_style(ctx, id, session);
        ctx.request_repaint();
    }
    placement
}

/// Show or clear the toolbar hint without clearing messages about other operations.
pub fn set_toolbar_space_hint(message: &mut Option<Message>, show: bool) {
    if show {
        *message = Some(Text::EditorSpace.into());
    } else if matches!(message, Some(Message::Text(Text::EditorSpace, _))) {
        *message = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Changed,
    Apply,
    Cancel,
    PositionToolbar(egui::Pos2),
    Clipboard(crate::editor::ClipboardAction),
    History(crate::editor::HistoryAction),
}

pub enum CommandEffect {
    Finish { apply: bool },
    MoveToolbar(egui::Pos2),
    ResizeForCrop(Zoom),
    Repaint,
}

#[derive(Clone)]
struct EditBinding {
    pin: u64,
    session: Weak<Mutex<Session>>,
}

fn binding_key() -> egui::Id {
    egui::Id::unique("active-pin-editor")
}

pub(crate) fn attach(ctx: &egui::Context, id: u64, session: &Arc<Mutex<Session>>) {
    // Drawing and input can find the session without keeping its document alive.
    let binding = EditBinding {
        pin: id,
        session: Arc::downgrade(session),
    };
    ctx.data_mut(|data| data.insert_temp(binding_key(), binding));
}

pub fn active_pin(ctx: &egui::Context) -> Option<u64> {
    active_target(ctx, None).map(|(id, _)| id)
}

pub(super) fn active_target(ctx: &egui::Context, pin: Option<u64>) -> Option<(u64, u64)> {
    let binding = ctx
        .data(|data| data.get_temp::<EditBinding>(binding_key()))
        .filter(|binding| pin.is_none_or(|pin| pin == binding.pin))?;
    let session = binding.session.upgrade()?;
    let generation = session.lock().ok()?.active_generation()?;
    Some((binding.pin, generation))
}

pub fn begin(ctx: &egui::Context, id: u64, content: &mut PinContent) -> Option<u64> {
    if content.locked() || active_pin(ctx).is_some() {
        return None;
    }
    let bitmap = &content.bitmap;
    let shared = content
        .edits
        .get_or_insert_with(|| Arc::new(Mutex::new(Session::new(bitmap.pixels.clone()))));
    let generation = {
        let mut session = shared.lock().ok()?;
        session.begin(
            ctx,
            content.orientation,
            Some((&bitmap.pixels, &bitmap.texture)),
        );
        session.generation
    };
    attach(ctx, id, shared);
    super::pin::forget_input(ctx, id);
    Some(generation)
}
pub fn get(ctx: &egui::Context, id: u64) -> Option<Arc<Mutex<Session>>> {
    ctx.data(|data| data.get_temp::<EditBinding>(binding_key()))
        .filter(|binding| binding.pin == id)?
        .session
        .upgrade()
}
/// Process a command against the pin's current edit and return any work for its host.
pub fn handle_command(
    ctx: &egui::Context,
    id: u64,
    pin: &PinContent,
    generation: u64,
    command: Command,
) -> Option<CommandEffect> {
    if pin.locked() {
        return None;
    }
    let shared = get(ctx, id)?;
    let mut session = shared.lock().ok()?;
    if session.active_generation() != Some(generation) {
        return None;
    }
    Some(match command {
        Command::Apply => CommandEffect::Finish { apply: true },
        Command::Cancel => CommandEffect::Finish { apply: false },
        Command::PositionToolbar(position) => {
            session.toolbar_position = Some(position);
            CommandEffect::MoveToolbar(position)
        }
        Command::Clipboard(action) => {
            session.clipboard(ctx, action);
            CommandEffect::Repaint
        }
        Command::History(action) => session
            .history(action)
            .map_or(CommandEffect::Repaint, |crop| {
                CommandEffect::ResizeForCrop(crop.zoom(pin.orientation))
            }),
        Command::Changed => CommandEffect::Repaint,
    })
}

/// Finish the edit and replace the displayed bitmap only when pixels changed.
/// Return a resize for a changed crop. A locked pin can only cancel its edit.
pub fn finish(ctx: &egui::Context, id: u64, pin: &mut PinContent, apply: bool) -> Option<Zoom> {
    let crop = pin.edits().cloned().and_then(|shared| {
        let mut session = shared.lock().ok()?;
        if !session.is_active() {
            return None;
        }
        let result = session.finish(ctx, apply && !pin.locked());
        if let Some(pixels) = result.pixels {
            pin.bitmap = pin
                .bitmap
                .edited(ctx, id, pixels, session.document.revision().crop);
        }
        result.crop
    });
    detach(ctx, id);
    super::pin::forget_input(ctx, id);
    crop.map(|change| change.zoom(pin.orientation))
}
pub fn detach(ctx: &egui::Context, id: u64) {
    ctx.data_mut(|data| {
        if data
            .get_temp::<EditBinding>(binding_key())
            .is_some_and(|binding| binding.pin == id)
        {
            data.remove::<EditBinding>(binding_key());
        }
    });
    clear_text(ctx, id);
    styles::forget(ctx, id);
}
pub fn text_focused(ctx: &egui::Context, id: u64) -> bool {
    ctx.memory(|memory| memory.focused() == Some(text_input_id(id)))
}
fn text_input_id(id: u64) -> egui::Id {
    egui::Id::unique(("annotation-text", id))
}
fn canvas_id(id: u64) -> egui::Id {
    egui::Id::unique(("editor-canvas", id))
}
fn clear_text(ctx: &egui::Context, id: u64) {
    super::forget_text_input(ctx, text_input_id(id));
}
fn resize_cursor([x, y]: [i8; 2]) -> egui::CursorIcon {
    if x == 0 {
        egui::CursorIcon::ResizeVertical
    } else if y == 0 {
        egui::CursorIcon::ResizeHorizontal
    } else if x == y {
        egui::CursorIcon::ResizeNwSe
    } else {
        egui::CursorIcon::ResizeNeSw
    }
}
pub fn active(ctx: &egui::Context, id: u64) -> bool {
    active_target(ctx, Some(id)).is_some()
}
fn emit(id: u64, session: &Session, command: Command, events: &dyn Fn(PinAction)) {
    events(PinAction::Editor(id, session.generation, command));
}

fn shortcuts(ui: &egui::Ui, id: u64, session: &mut Session, events: &dyn Fn(PinAction)) {
    if ui.ctx().current_pass_index() != 0 || !ui.is_enabled() || !ui.input(|input| input.focused) {
        return;
    }
    // Confirm and cancel act on the current interaction once per physical press.
    // Shift+Enter remains available to the annotation's multiline TextEdit.
    ui.input_mut(|input| {
        input.events.retain(|event| {
            !matches!(event, egui::Event::Key { key, modifiers, pressed: true, repeat: true, .. }
                if *key == Key::Escape || (*key == Key::Enter && !modifiers.shift))
        });
    });
    if session.text_edit.is_some() || ui.ctx().text_edit_focused() {
        return;
    }
    // Leave Enter activation and arrow-key adjustments to focused egui controls.
    let control_focused = ui
        .ctx()
        .memory(|memory| memory.focused().is_some_and(|focus| focus != canvas_id(id)));
    let (undo, redo, apply, cancel, tool, delta, delete) = ui.input_mut(|input| {
        let redo = input.consume_shortcut(&REDO)
            || input.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::CTRL, Key::Y));
        let undo = input.consume_shortcut(&UNDO);
        let apply = !control_focused && input.consume_key(egui::Modifiers::NONE, Key::Enter);
        let cancel = input.consume_key(egui::Modifiers::NONE, Key::Escape);
        let tool = [
            (Key::V, Tool::Select),
            (Key::Num1, Tool::Crop),
            (Key::Num2, Tool::Arrow),
            (Key::Num3, Tool::Rectangle),
            (Key::Num4, Tool::Pen),
            (Key::Num5, Tool::Text),
        ]
        .into_iter()
        .find_map(|(key, tool)| {
            input
                .consume_key(egui::Modifiers::NONE, key)
                .then_some(tool)
        });
        let mut delta = egui::Vec2::ZERO;
        if !control_focused
            && !input.modifiers.command
            && !input.modifiers.ctrl
            && !input.modifiers.alt
        {
            let step = if input.modifiers.shift {
                FAST_NUDGE_PIXELS
            } else {
                NUDGE_PIXELS
            };
            for event in &input.events {
                if let egui::Event::Key {
                    key, pressed: true, ..
                } = event
                {
                    delta += match key {
                        Key::ArrowLeft => egui::vec2(-step, 0.0),
                        Key::ArrowRight => egui::vec2(step, 0.0),
                        Key::ArrowUp => egui::vec2(0.0, -step),
                        Key::ArrowDown => egui::vec2(0.0, step),
                        _ => egui::Vec2::ZERO,
                    };
                }
            }
            input.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Key {
                        key: Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown,
                        pressed: true,
                        ..
                    }
                )
            });
        }
        let delete = input.consume_key(egui::Modifiers::NONE, Key::Delete)
            || input.consume_key(egui::Modifiers::NONE, Key::Backspace);
        (undo, redo, apply, cancel, tool, delta, delete)
    });
    if cancel && session.style_open {
        close_style(ui.ctx(), id, session);
        emit(id, session, Command::Changed, events);
        return;
    }
    if cancel {
        session.finish_drag(false);
        emit(id, session, Command::Cancel, events);
        return;
    }
    if apply {
        emit(id, session, Command::Apply, events);
        return;
    }
    if undo || redo {
        emit(
            id,
            session,
            Command::History(if undo {
                crate::editor::HistoryAction::Undo
            } else {
                crate::editor::HistoryAction::Redo
            }),
            events,
        );
    }
    if let Some(tool) = tool {
        session.select_tool(tool);
    }
    if delta != egui::Vec2::ZERO {
        let mut delta = delta;
        if session.orientation.horizontal {
            delta.x = -delta.x;
        }
        if session.orientation.vertical {
            delta.y = -delta.y;
        }
        session.nudge(delta);
    }
    if delete {
        session.delete_selected();
    }
    if tool.is_some() || delta != egui::Vec2::ZERO || delete {
        emit(id, session, Command::Changed, events);
    }
}

pub fn toolbar(
    ui: &mut egui::Ui,
    id: u64,
    session: &mut Session,
    layout: ToolbarLayout,
    placement: Option<ToolbarPlacement>,
    events: &dyn Fn(PinAction),
) -> Rect {
    if !session.is_active() {
        return Rect::NOTHING;
    }
    if MenuInput::blocks_input(ui.ctx()) {
        ui.disable();
    }
    let locale = i18n::locale(ui.ctx());
    shortcuts(ui, id, session, events);
    let button_width = layout.button_width;
    layout
        .frame(ui.style())
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = layout.gap;
            ui.horizontal(|ui| {
                drag::handle(ui, id, session, placement, events);
                for (index, tool) in Tool::ALL.into_iter().enumerate() {
                    let shortcut = if index == 0 {
                        "V".to_owned()
                    } else {
                        index.to_string()
                    };
                    let icon = if tool == Tool::Rectangle {
                        icons::Icon::Shape(session.style.stroke.shape)
                    } else {
                        icons::Icon::Tool(tool)
                    };
                    if icon_button(
                        ui,
                        button_width,
                        icon,
                        locale.text(tool.text()),
                        &shortcut,
                        Some(session.tool == tool),
                        true,
                    )
                    .clicked()
                    {
                        close_style(ui.ctx(), id, session);
                        session.select_tool(tool);
                        emit(id, session, Command::Changed, events);
                    }
                }
                divider(ui, layout.divider_width);
                let style = icon_button(
                    ui,
                    button_width,
                    icons::Icon::Style,
                    locale.text(Text::MarkStyle),
                    "",
                    Some(session.style_open),
                    true,
                );
                let rect = style.rect;
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        egui::pos2(rect.center().x, rect.bottom() - 3.0),
                        egui::vec2(14.0, 3.0),
                    ),
                    1,
                    session.style.color,
                );
                if style.clicked() && ui.ctx().current_pass_index() == 0 {
                    if session.style_open {
                        close_style(ui.ctx(), id, session);
                    } else {
                        session.style_open = true;
                    }
                    emit(id, session, Command::Changed, events);
                }
                divider(ui, layout.divider_width);
                let undo = icon_button(
                    ui,
                    button_width,
                    icons::Icon::Undo,
                    locale.text(Text::Undo),
                    &ui.ctx().format_shortcut(&UNDO),
                    None,
                    session.document.can_undo(),
                )
                .clicked();
                let redo = icon_button(
                    ui,
                    button_width,
                    icons::Icon::Redo,
                    locale.text(Text::Redo),
                    &ui.ctx().format_shortcut(&REDO),
                    None,
                    session.document.can_redo(),
                )
                .clicked();
                if undo || redo {
                    emit(
                        id,
                        session,
                        Command::History(if undo {
                            crate::editor::HistoryAction::Undo
                        } else {
                            crate::editor::HistoryAction::Redo
                        }),
                        events,
                    );
                }
                divider(ui, layout.divider_width);
                if icon_button(
                    ui,
                    button_width,
                    icons::Icon::Cancel,
                    locale.text(Text::CancelEdit),
                    "Esc",
                    None,
                    true,
                )
                .clicked()
                {
                    emit(id, session, Command::Cancel, events);
                }
                if icon_button(
                    ui,
                    button_width,
                    icons::Icon::Done,
                    locale.text(Text::DoneEditing),
                    "Enter",
                    None,
                    true,
                )
                .clicked()
                {
                    emit(id, session, Command::Apply, events);
                }
            });
        })
        .response
        .rect
}

fn divider(ui: &mut egui::Ui, width: f32) {
    let (_, rect) = ui.allocate_space(egui::vec2(width, BUTTON_SIZE));
    ui.painter().vline(
        rect.center().x,
        rect.center().y - 9.0..=rect.center().y + 9.0,
        ui.visuals().window_stroke,
    );
}

fn icon_button(
    ui: &mut egui::Ui,
    width: f32,
    icon: icons::Icon,
    label: &str,
    shortcut: &str,
    selected: Option<bool>,
    enabled: bool,
) -> egui::Response {
    let mut button = egui::Button::new(())
        .min_size(egui::vec2(width, BUTTON_SIZE))
        .frame_when_inactive(selected == Some(true));
    if let Some(selected) = selected {
        button = button.selected(selected);
    }
    if icon == icons::Icon::Done {
        button = button.fill(ui.visuals().selection.bg_fill);
    }
    let response = ui.add_enabled(enabled, button);
    let color = if icon == icons::Icon::Done {
        ui.visuals().selection.stroke.color
    } else {
        ui.style()
            .interact_selectable(&response, selected == Some(true))
            .fg_stroke
            .color
    };
    icons::paint(ui.painter(), response.rect, icon, color);
    response.widget_info(|| match selected {
        Some(selected) => {
            egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), selected, label)
        }
        None => egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), label),
    });
    let tooltip = if shortcut.is_empty() {
        label.to_owned()
    } else {
        format!("{label} · {shortcut}")
    };
    response.hint(tooltip)
}
