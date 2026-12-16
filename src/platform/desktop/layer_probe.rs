use super::*;

struct Probe;

static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

impl log::Log for Probe {
    fn enabled(&self, meta: &log::Metadata<'_>) -> bool {
        meta.target() == "eframe::native::run"
    }

    fn log(&self, item: &log::Record<'_>) {
        if self.enabled(item.metadata()) {
            let text = item.args().to_string();
            if text.starts_with("RedrawRequested is overdue") {
                report(text);
            }
        }
    }

    fn flush(&self) {}
}

pub(super) fn init() {
    if std::env::var_os("SNIP2PIN_QA_LAYER_TRACE").is_some() && log::set_logger(&Probe).is_ok() {
        START.get_or_init(Instant::now);
        log::set_max_level(log::LevelFilter::Trace);
        report(format!("immediate {}", immediate()));
    }
}

fn report(text: String) {
    if let Some(start) = START.get() {
        eprintln!("[DEBUG-layer] {} {text}", start.elapsed().as_millis());
    }
}

pub(super) fn immediate() -> bool {
    std::env::var_os("SNIP2PIN_QA_IMMEDIATE").is_some()
}

pub(super) fn show(
    ctx: &egui::Context,
    ready: bool,
    id: ViewportId,
    builder: egui::ViewportBuilder,
    paint: impl Fn(&mut egui::Ui, egui::ViewportClass) + Send + Sync + 'static,
) {
    if ready && immediate() {
        ctx.show_viewport_immediate(id, builder, paint);
    } else {
        ctx.show_viewport_deferred(id, builder, paint);
    }
}

pub(super) fn frame(ui: &egui::Ui, display: u32, active: bool, preparing: bool) {
    if START.get().is_none() {
        return;
    }
    ui.input(|input| {
        let mut buttons = String::new();
        for event in &input.events {
            match event {
                egui::Event::PointerButton { pressed, .. } => {
                    buttons.push(if *pressed { 'P' } else { 'R' });
                }
                egui::Event::PointerMoved(_) => buttons.push('M'),
                egui::Event::PointerGone => buttons.push('G'),
                _ => {}
            }
        }
        let held = input.pointer.primary_down();
        report(format!(
            "display={display} active={active} preparing={preparing} held={held} events={buttons}"
        ));
    });
}
