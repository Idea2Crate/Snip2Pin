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

fn forget_text_input(ctx: &eframe::egui::Context, id: eframe::egui::Id) {
    ctx.memory_mut(|memory| {
        memory
            .data
            .remove::<eframe::egui::text_edit::TextEditState>(id);
        memory.surrender_focus(id);
    });
}

fn tooltip(ui: &mut eframe::egui::Ui, text: &str) {
    let margin = eframe::egui::Frame::popup(ui.style())
        .total_margin()
        .sum()
        .x;
    let width = (ui.ctx().content_rect().width() - margin).max(0.0);
    ui.set_max_width(width.min(ui.spacing().tooltip_width));
    ui.add(eframe::egui::Label::new(text).wrap());
}
