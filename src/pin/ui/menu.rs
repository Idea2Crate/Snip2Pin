//! Present pin commands as a compact page or an adjacent submenu.
use super::{Action, MenuInput, PIN};
use crate::i18n::{Text, tag};
use eframe::egui::{self, Pos2, Rect, containers::menu::SubMenuButton};
use snip2pin::pin::{MenuCommand, TextRecognition};

const MENU_PADDING: f32 = 8.0;
const MENU_ROWS: usize = 6;
pub const MENU_SIZE: egui::Vec2 = egui::vec2(
    PIN.menu_width,
    MENU_PADDING * 2.0
        + PIN.menu_row_height * MENU_ROWS as f32
        + PIN.menu_gap * (MENU_ROWS - 1) as f32,
);

pub fn fallback_menu(
    ui: &mut egui::Ui,
    id: u64,
    locked: bool,
    recognition: &TextRecognition,
) -> Option<Action> {
    let target = MenuInput::current(ui.ctx()).filter(|target| target.id == id)?;
    let more = target.more_actions;
    let locale = crate::i18n::locale(ui.ctx());
    let os = ui.ctx().os();
    let editing = crate::ui::editor::active(ui.ctx(), id);
    let bounds = ui.max_rect().shrink(MENU_PADDING);
    let buttons = ui.scope_id().with(("pin-menu-buttons", id));
    let [copy, edit, lock] = MenuCommand::PRIMARY.map(Some);
    let [text, cut, paste, restore, horizontal, vertical] =
        MenuCommand::secondary(recognition).map(Some);
    let rows: &[[Option<MenuCommand>; 2]] = if more {
        &[
            [text, None],
            [cut, paste],
            [restore, None],
            [horizontal, None],
            [vertical, None],
            [None, None],
        ]
    } else {
        &[
            [copy, None],
            [edit, None],
            [lock, None],
            [None, None],
            [Some(MenuCommand::Close), None],
        ]
    };
    let height = (bounds.height() - PIN.menu_gap * (rows.len() - 1) as f32) / rows.len() as f32;
    for (index, &row) in rows.iter().enumerate() {
        let rect = Rect::from_min_size(
            bounds.min + egui::vec2(0.0, index as f32 * (height + PIN.menu_gap)),
            egui::vec2(bounds.width(), height),
        );
        if row[0].is_none() {
            let caption = if more { Text::Back } else { Text::MoreActions };
            let button = if more {
                egui::Button::new(locale.text(caption))
            } else {
                egui::Button::new(locale.text(caption)).right_text(SubMenuButton::arrow_atom(None))
            };
            // Both pages use the same navigation control, at different positions.
            if caption
                .tag(menu_button(ui, buttons.with("page"), rect, button, true))
                .clicked()
            {
                MenuInput::set_more_actions(ui.ctx(), id, !more);
            }
            continue;
        }
        for (column, command) in row.into_iter().flatten().enumerate() {
            let rect = if row[1].is_some() {
                let width = (rect.width() - PIN.menu_gap) / 2.0;
                Rect::from_min_size(
                    rect.min + egui::vec2(column as f32 * (width + PIN.menu_gap), 0.0),
                    egui::vec2(width, rect.height()),
                )
            } else {
                rect
            };
            let label = if command == MenuCommand::Paste && row[1].is_some() {
                crate::i18n::Text::PasteShort
            } else {
                command.text(locked, recognition)
            };
            if tag(
                command.key(),
                menu_button(
                    ui,
                    buttons.with(command.key()),
                    rect,
                    command_button(locale.text(label), command, os),
                    command.enabled_in_menu(locked, editing, recognition),
                ),
            )
            .clicked()
            {
                return Some(Action::from_menu(id, command));
            }
        }
    }
    None
}

/// Show a context menu on a surface with room for an adjacent submenu.
/// Release its menu target before handing the selected command back to the host.
pub fn floating_menu(
    ui: &egui::Ui,
    id: u64,
    position: Pos2,
    locked: bool,
    recognition: &TextRecognition,
) -> Option<Action> {
    let ctx = ui.ctx();
    let locale = crate::i18n::locale(ctx);
    let editing = crate::ui::editor::active(ctx, id);
    let mut open = ui.input(|input| input.focused);
    let width = PIN
        .menu_width
        .min((ctx.content_rect().width() / 2.0 - MENU_PADDING * 2.0).max(1.0));
    let mut selected = None;
    let mut show_command = |ui: &mut egui::Ui, command: MenuCommand| {
        let button = command_button(
            locale.text(command.text(locked, recognition)),
            command,
            ctx.os(),
        );
        if tag(
            command.key(),
            ui.add_enabled(
                command.enabled_in_menu(locked, editing, recognition),
                button,
            ),
        )
        .clicked()
        {
            selected = Some(Action::from_menu(id, command));
            ui.close();
        }
    };
    egui::Popup::new(
        ui.scope_id().with(("pin-menu", id)),
        ctx.clone(),
        position,
        ui.layer_id(),
    )
    .kind(egui::PopupKind::Menu)
    .layout(egui::Layout::top_down_justified(egui::Align::Min))
    .width(width)
    .open_bool(&mut open)
    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
    .show(|ui| {
        ui.set_width(width);
        for command in MenuCommand::PRIMARY {
            show_command(ui, command);
        }
        let (submenu, _) = SubMenuButton::new(locale.text(Text::MoreActions)).ui(ui, |ui| {
            ui.set_width(width);
            for command in MenuCommand::secondary(recognition) {
                show_command(ui, command);
            }
        });
        Text::MoreActions.tag(submenu);
        show_command(ui, MenuCommand::Close);
    });
    if !open || selected.is_some() {
        MenuInput::close(ctx);
    }
    selected
}

fn command_button(
    label: &str,
    command: MenuCommand,
    os: egui::os::OperatingSystem,
) -> egui::Button<'_> {
    use global_hotkey::hotkey::{Code, Modifiers};

    let mut button = egui::Button::new(label).truncate();
    if let Some((modifiers, code)) = command.shortcut(os) {
        let prefix = if modifiers.contains(Modifiers::META) {
            "⌘"
        } else if modifiers.contains(Modifiers::CONTROL) {
            "Ctrl+"
        } else {
            ""
        };
        let key = code.to_string();
        let key = if code == Code::Escape {
            "Esc"
        } else {
            key.strip_prefix("Key")
                .or_else(|| key.strip_prefix("Digit"))
                .unwrap_or(&key)
        };
        button = button.shortcut_text(format!("{prefix}{key}"));
    }
    button
}

fn menu_button(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: Rect,
    button: egui::Button<'_>,
    enabled: bool,
) -> egui::Response {
    let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
    let mut slot = egui::UiBuilder::new()
        .scope_id(id)
        .max_rect(rect)
        .layout(layout);
    if !enabled {
        slot = slot.disabled();
    }
    ui.scope_builder(slot, |ui| ui.add(button)).inner
}
