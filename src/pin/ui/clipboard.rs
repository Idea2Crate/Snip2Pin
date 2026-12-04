use super::Action;
use crate::{editor::ClipboardAction, ui::editor};
use egui::{self, Event, Key, KeyboardShortcut, Modifiers};
use std::sync::Arc;

#[derive(Clone, Copy)]
struct EditorTarget {
    pin: u64,
    generation: u64,
}

impl EditorTarget {
    fn active(ctx: &egui::Context, target_pin: Option<u64>) -> Option<Self> {
        let (pin, generation) = editor::active_target(ctx, target_pin)?;
        Some(Self { pin, generation })
    }

    fn action(self, clipboard: ClipboardAction) -> Action {
        Action::Editor(
            self.pin,
            self.generation,
            editor::Command::Clipboard(clipboard),
        )
    }
}

/// Return the replacement for an image command when the active editor owns it.
/// Commands already sent to the editor keep their original generation.
pub fn editor_clipboard_action(ctx: &egui::Context, action: &Action) -> Option<Action> {
    let (pin, clipboard) = match action {
        Action::TransferImage { id, cut: true } => (Some(*id), ClipboardAction::Cut),
        Action::TransferImage { id, cut: false } => (Some(*id), ClipboardAction::Copy),
        Action::RequestPaste(id) => (Some(*id), ClipboardAction::Paste),
        Action::Paste { source_pin, .. } => (*source_pin, ClipboardAction::Paste),
        _ => return None,
    };
    Some(EditorTarget::active(ctx, pin)?.action(clipboard))
}

fn accepts_clipboard_input(ui: &egui::Ui) -> bool {
    ui.ctx().current_pass_index() == 0
        && super::pin_input_enabled(ui)
        && ui.input(|input| input.viewport().focused != Some(false))
}

/// Consume semantic clipboard events once; a text editor keeps its normal behavior.
/// The active mark editor owns clipboard commands before the host sees them.
/// An independent pin viewport routes only to its own editor.
pub fn route_clipboard(
    ui: &egui::Ui,
    focused: Option<(u64, bool)>,
    pin_viewport: Option<u64>,
    emit: &dyn Fn(Action),
) {
    if !accepts_clipboard_input(ui) {
        return;
    }
    let editor_target = EditorTarget::active(ui.ctx(), pin_viewport);
    if editor_target.is_some() && !ui.input(|input| input.focused) {
        return;
    }
    let focused_pin = focused.map(|(id, _)| id);
    let selection = focused_pin
        .filter(|_| {
            editor_target.is_none() && ui.input(|input| input.events.contains(&Event::Copy))
        })
        .and_then(|id| super::text_selection::copy(ui.ctx(), id));
    let to_action = |command, image: Option<&Arc<egui::ColorImage>>| {
        if let Some(target) = editor_target {
            return Some(target.action(command));
        }
        match command {
            ClipboardAction::Copy => focused_pin.map(|id| {
                selection
                    .clone()
                    .map_or(Action::TransferImage { id, cut: false }, |selection| {
                        Action::CopyImageText {
                            id,
                            selection: Some(selection),
                        }
                    })
            }),
            ClipboardAction::Cut => focused.and_then(|(id, locked)| {
                (!locked).then_some(Action::TransferImage { id, cut: true })
            }),
            ClipboardAction::Paste => Some(Action::Paste {
                image: image.cloned(),
                source_pin: pin_viewport,
            }),
        }
    };
    let actions = ui.input_mut(|input| {
        let mut actions = Vec::new();
        input.events.retain(|event| {
            let (command, image) = match event {
                Event::Copy => (ClipboardAction::Copy, None),
                Event::Cut => (ClipboardAction::Cut, None),
                Event::Paste(_) => (ClipboardAction::Paste, None),
                Event::PasteImage(image) => (ClipboardAction::Paste, Some(image)),
                _ => return true,
            };
            let Some(action) = to_action(command, image) else {
                return true;
            };
            if editor_target.is_none() || !actions.iter().any(|(seen, _)| *seen == command) {
                actions.push((command, action));
            }
            false
        });
        for (key, command) in [
            (Key::C, ClipboardAction::Copy),
            (Key::X, ClipboardAction::Cut),
            (Key::V, ClipboardAction::Paste),
        ] {
            if (editor_target.is_some() || command == ClipboardAction::Paste)
                && input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key))
                && !actions.iter().any(|(seen, _)| *seen == command)
                && let Some(action) = to_action(command, None)
            {
                actions.push((command, action));
            }
        }
        actions
    });
    if !actions.is_empty() {
        for (_, action) in actions {
            emit(action);
        }
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
    }
}
