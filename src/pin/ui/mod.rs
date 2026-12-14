use super::{
    pointer::{focus_lost, point_in_layer},
    style::PIN,
};
use eframe::egui::{
    self, Color32, Pos2, Rect, ResizeDirection, Sense, TextureHandle, ViewportCommand,
};
use snip2pin::pin::{ImageTextSelection, MenuCommand, Orientation, Zoom, can_transform};

mod clipboard;
mod input;
mod keyboard;
mod menu;
mod menu_input;
mod session;
mod text_selection;
mod tooltip;
pub use clipboard::{editor_clipboard_action, route_clipboard};
pub use menu::{MENU_SIZE, fallback_menu, floating_menu};
pub use menu_input::{MenuInput, MenuTarget};
pub use text_selection::{copy_image_text, publish_image_text, retry_image_text};

/// Release view state and report whether the removed pin owned the menu.
pub fn forget(ctx: &egui::Context, id: u64) -> bool {
    let closed_menu = MenuInput::close_for_pin(ctx, id);
    text_selection::forget(ctx, id);
    super::editor::detach(ctx, id);
    super::launcher::forget_pin(ctx, id);
    forget_gestures(ctx, id);
    closed_menu
}

pub fn forget_input(ctx: &egui::Context, id: u64) {
    text_selection::clear(ctx, id);
    forget_gestures(ctx, id);
}

fn forget_gestures(ctx: &egui::Context, id: u64) {
    ctx.data_mut(|data| data.remove::<bool>(locked_press_key(id)));
    forget_adjustments(ctx, id);
}

fn locked_press_key(id: u64) -> egui::Id {
    egui::Id::unique(("pin-locked-press", id))
}

fn forget_adjustments(ctx: &egui::Context, id: u64) {
    keyboard::forget(ctx, id);
    ctx.data_mut(|data| {
        data.remove::<session::Session>(session::key(id));
        if data
            .get_temp::<session::Owner>(session::owner_key())
            .is_some_and(|owner| owner.pin == id)
        {
            data.remove::<session::Owner>(session::owner_key());
        }
    });
}

pub fn route_gesture(ui: &egui::Ui, emit: &dyn Fn(Action)) {
    let ctx = ui.ctx();
    if ctx.current_pass_index() != 0 {
        return;
    }
    let Some(owner) = ctx
        .data(|data| data.get_temp::<session::Owner>(session::owner_key()))
        .filter(|owner| owner.viewport != ctx.viewport_id())
    else {
        return;
    };
    if pin_input_enabled(ui) {
        input::adjust(ui, owner.pin, false, InputSpace::default(), true, emit);
    } else {
        forget_adjustments(ctx, owner.pin);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    LocatePin(u64),
    RenamePin(u64, String),
    EditPin(u64),
    Editor(u64, u64, super::editor::Command),
    UnlockAll,
    UnlockHint(u64),
    TransferImage {
        id: u64,
        cut: bool,
    },
    CopyImageText {
        id: u64,
        selection: Option<ImageTextSelection>,
    },
    RetryImageText(u64),
    RequestPaste(u64),
    Paste {
        /// Native hosts can read the clipboard when the event carries no image.
        image: Option<std::sync::Arc<egui::ColorImage>>,
        /// A pin window can paste into its own editor only.
        source_pin: Option<u64>,
    },
    ClosePin(u64),
    ClosePins,
    MenuPin(u64, Pos2),
    ToggleLock(u64),
    Zoom(u64, Vec<Zoom>),
    Move(u64, [i32; 2]),
    Flip(u64, bool),
}

impl Action {
    pub fn from_menu(id: u64, command: MenuCommand) -> Self {
        match command {
            MenuCommand::FlipHorizontal => Self::Flip(id, true),
            MenuCommand::FlipVertical => Self::Flip(id, false),
            MenuCommand::Copy => Self::TransferImage { id, cut: false },
            MenuCommand::CopyText => Self::CopyImageText {
                id,
                selection: None,
            },
            MenuCommand::RetryText => Self::RetryImageText(id),
            MenuCommand::Edit => Self::EditPin(id),
            MenuCommand::Cut => Self::TransferImage { id, cut: true },
            MenuCommand::Paste => Self::RequestPaste(id),
            MenuCommand::ToggleLock => Self::ToggleLock(id),
            MenuCommand::RestoreSize => Self::Zoom(id, vec![Zoom::Original]),
            MenuCommand::Close => Self::ClosePin(id),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Interaction {
    pub locked: bool,
    pub orientation: Orientation,
    /// Focus reported by the current window host.
    pub focused: bool,
    pub space: InputSpace,
    /// Usable bounds in desktop points for a non-interactive pointer tooltip.
    pub tooltip_area: Option<Rect>,
}

#[derive(Clone, Copy, Debug)]
pub struct InputSpace {
    /// Observed content origin in UI desktop points; absent on native Wayland.
    pub origin: Option<Pos2>,
    /// Native screen units per UI point (macOS points, physical pixels elsewhere).
    pub scale: f32,
}

impl Default for InputSpace {
    fn default() -> Self {
        Self {
            origin: None,
            scale: 1.0,
        }
    }
}

fn pin_input_enabled(ui: &egui::Ui) -> bool {
    ui.is_enabled()
        && !ui.ctx().text_edit_focused()
        && !egui::Popup::is_any_open(ui.ctx())
        && !ui.input(focus_lost)
}

/// Paint the shared pin view; dragging the body remains a native operation.
pub fn show(
    ui: &mut egui::Ui,
    id: u64,
    texture: &TextureHandle,
    interaction: Interaction,
    events: &dyn Fn(Action),
    mut host: impl FnMut(ViewportCommand),
) {
    let bounds = ui.max_rect();
    let focused = interaction.focused;
    let editor = super::editor::get(ui.ctx(), id)
        .filter(|session| session.lock().is_ok_and(|session| session.is_active()));
    let editing = editor.is_some();
    let transformable = can_transform(interaction.locked, editing);
    let close = !interaction.locked && close_requested(ui, focused);
    let enabled = (editing || !close) && pin_input_enabled(ui);
    let response = ui.interact(
        bounds,
        ui.scope_id().with(("pin-image", id)),
        if editing {
            Sense::hover()
        } else {
            Sense::drag()
        },
    );
    let inset = PIN.resize_inset;
    let point = ui.input(|input| input.pointer.interact_pos());
    let hit = |point| point_in_layer(ui, bounds, point);
    let edge = point
        .filter(|point| !interaction.locked && hit(*point))
        .and_then(|point| resize_direction(bounds, point, inset));
    if enabled && transformable && response.hovered() {
        ui.ctx()
            .set_cursor_icon(edge.map(resize_cursor).unwrap_or(egui::CursorIcon::Grab));
    }
    let first_pass = ui.ctx().current_pass_index() == 0;
    let presses = ui.input(|input| {
        let mut presses = input.events.iter().rev().filter_map(|event| match event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers,
            } => Some((*pos, *modifiers)),
            _ => None,
        });
        [presses.next(), presses.next(), presses.next()]
    });
    let selection_presses = presses.map(|press| {
        press
            .filter(|(point, modifiers)| {
                interaction.locked
                    || (modifiers.alt && resize_direction(bounds, *point, inset).is_none())
            })
            .map(|(point, _)| point)
            .filter(|point| hit(*point))
    });
    let selecting_text = text_selection::interact(
        &response,
        id,
        interaction,
        enabled && !editing,
        selection_presses,
        point.filter(|point| response.hovered() && edge.is_none() && hit(*point)),
    );
    let pressed = presses[0].map(|(point, _)| point);
    let pressed_on_image = enabled && pressed.is_some_and(hit);
    if first_pass {
        let menu = point.filter(|&point| {
            enabled && ui.input(|input| input.pointer.secondary_clicked()) && hit(point)
        });
        if let Some(point) = menu {
            events(Action::MenuPin(id, point));
        }
        let down = ui.input(|input| input.pointer.primary_down());
        let window_input = transformable && enabled && menu.is_none();
        let resize = pressed
            .filter(|_| window_input && pressed_on_image && down)
            .and_then(|point| resize_direction(bounds, point, inset));
        if let Some(direction) = resize {
            host(ViewportCommand::BeginResize(direction));
        }
        let adjust = window_input && resize.is_none() && !selecting_text;
        if adjust {
            input::adjust(ui, id, focused, interaction.space, false, events);
        } else {
            forget_adjustments(ui.ctx(), id);
        }
        if window_input
            && focused
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::E))
        {
            events(Action::EditPin(id));
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
        if adjust && pressed_on_image && down {
            host(ViewportCommand::StartDrag);
        }
        let key = locked_press_key(id);
        let eligible = ui.ctx().data_mut(|data| {
            if !interaction.locked || !enabled {
                data.remove::<bool>(key);
                return false;
            }
            if pressed.is_some() {
                data.insert_temp(key, pressed_on_image && !selecting_text);
            }
            let eligible = data.get_temp::<bool>(key).unwrap_or(false);
            if !down {
                data.remove::<bool>(key);
            }
            eligible
        });
        let moved = down
            && response.dragged_by(egui::PointerButton::Primary)
            && ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
        if interaction.locked
            && enabled
            && !selecting_text
            && (pressed_on_image || (eligible && moved))
        {
            events(Action::UnlockHint(id));
        }
        if close && (!editing || ui.input(|input| input.viewport().close_requested())) {
            events(Action::ClosePin(id));
        }
        if menu.is_some() || pressed_on_image {
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    }
    if !editor.is_some_and(|session| {
        super::editor::paint(ui, id, &session, focused, !interaction.locked, events)
    }) {
        ui.painter().image(
            texture.id(),
            bounds,
            interaction.orientation.uv(),
            Color32::WHITE,
        );
        text_selection::paint(ui, id, bounds, interaction.orientation);
    }
    if interaction.locked && ui.input(|input| input.viewport().close_requested()) {
        host(ViewportCommand::CancelClose);
    }
    if focused {
        ui.painter().rect_stroke(
            bounds,
            0,
            egui::Stroke::new(
                PIN.highlight_stroke_pixels / ui.ctx().pixels_per_point(),
                PIN.highlight,
            ),
            egui::StrokeKind::Inside,
        );
    }
}

fn close_requested(ui: &egui::Ui, focused: bool) -> bool {
    ui.is_enabled()
        && (ui.input(|input| input.viewport().close_requested())
            || (focused
                && !ui.ctx().text_edit_focused()
                && !egui::Popup::is_any_open(ui.ctx())
                && ui.input(|input| {
                    input.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Key {
                                key: egui::Key::Escape,
                                pressed: true,
                                repeat: false,
                                ..
                            }
                        )
                    })
                })))
}

pub(super) fn resize_direction(bounds: Rect, point: Pos2, inset: f32) -> Option<ResizeDirection> {
    if !bounds.contains(point) {
        return None;
    }
    let hit = egui::vec2(
        inset.min(bounds.width() / 3.0),
        inset.min(bounds.height() / 3.0),
    );
    let horizontal = if point.x < bounds.min.x + hit.x {
        -1
    } else if point.x > bounds.max.x - hit.x {
        1
    } else {
        0
    };
    let vertical = if point.y < bounds.min.y + hit.y {
        -1
    } else if point.y > bounds.max.y - hit.y {
        1
    } else {
        0
    };
    use ResizeDirection::*;
    match (horizontal, vertical) {
        (-1, -1) => Some(NorthWest),
        (0, -1) => Some(North),
        (1, -1) => Some(NorthEast),
        (-1, 0) => Some(West),
        (1, 0) => Some(East),
        (-1, 1) => Some(SouthWest),
        (0, 1) => Some(South),
        (1, 1) => Some(SouthEast),
        _ => None,
    }
}

fn resize_cursor(direction: ResizeDirection) -> egui::CursorIcon {
    use ResizeDirection::*;
    match direction {
        North | South => egui::CursorIcon::ResizeVertical,
        West | East => egui::CursorIcon::ResizeHorizontal,
        NorthWest | SouthEast => egui::CursorIcon::ResizeNwSe,
        NorthEast | SouthWest => egui::CursorIcon::ResizeNeSw,
    }
}

#[cfg(test)]
mod tests;
