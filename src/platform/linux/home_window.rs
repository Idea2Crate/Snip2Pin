use super::{HomeWindowBackend, Native};
use winit::platform::x11::EventLoopBuilderExtX11;

impl HomeWindowBackend for Native {
    fn configure(options: &mut eframe::NativeOptions, _background: bool) {
        // XWayland preserves window-level requests that native Wayland cannot make.
        if std::env::var_os("DISPLAY").is_some() {
            options.event_loop_builder = Some(Box::new(|builder| {
                builder.with_x11();
            }));
        }
    }
}
