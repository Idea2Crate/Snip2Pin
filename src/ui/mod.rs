#[path = "../editor/ui/mod.rs"]
pub mod editor;
mod icons;
#[path = "../home/mod.rs"]
pub mod launcher;
#[path = "../capture/overlay.rs"]
pub mod overlay;
#[path = "../pin/ui/mod.rs"]
pub mod pin;
mod pointer;
pub mod screen_hint;
pub mod shortcut;
pub mod style;
pub mod tooltip;

fn forget_text_input(ctx: &eframe::egui::Context, id: eframe::egui::Id) {
    ctx.memory_mut(|memory| {
        memory
            .data
            .remove::<eframe::egui::text_edit::TextEditState>(id);
        memory.surrender_focus(id);
    });
}
