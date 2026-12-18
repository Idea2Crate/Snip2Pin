use x11rb::{connection::Connection, protocol::xproto::ConnectionExt};

// Disposable validation build. Only the first synthetic pin in the QA session.
#[derive(Default)]
pub(crate) struct InputProbe(usize);

impl egui::Plugin for InputProbe {
    fn debug_name(&self) -> &'static str {
        "Pin QA"
    }

    fn input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if input.viewport_id != crate::app::pins::pin_id(1) {
            return;
        }
        self.0 += 1;
        let batch = self.0;
        let mode = std::env::var("S2P_PIN_QA").unwrap_or_default();
        let activating = input.events.contains(&egui::Event::WindowFocused(true));
        let batch_alt = input
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::ModifiersChanged(m) if m.alt));
        for event in &mut input.events {
            match event {
                egui::Event::PointerButton {
                    pressed,
                    modifiers,
                    button: egui::PointerButton::Primary,
                    ..
                } => {
                    let alt = modifiers.alt;
                    let focused = input.focused;
                    let physical = *pressed && mode != "observe" && mod1().unwrap_or_default();
                    eprintln!(
                        "[pin-qa] {batch} down={pressed} alt={alt} focused={focused} mod1={physical}"
                    );
                    if *pressed && !alt {
                        modifiers.alt = match mode.as_str() {
                            "batch" => activating && batch_alt,
                            "mask" => (!focused || activating) && physical,
                            _ => false,
                        };
                    }
                }
                egui::Event::WindowFocused(f) => eprintln!("[pin-qa] {batch} focus={f}"),
                egui::Event::ModifiersChanged(m) => eprintln!("[pin-qa] {batch} alt={}", m.alt),
                egui::Event::PointerGone => eprintln!("[pin-qa] {batch} left"),
                _ => {}
            }
        }
    }
}

fn mod1() -> Option<bool> {
    use x11rb::protocol::xproto::KeyButMask;
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let mask = conn.query_pointer(root).ok()?.reply().ok()?.mask;
    Some(mask.contains(KeyButMask::MOD1))
}
