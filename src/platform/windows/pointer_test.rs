//! Exercise the Win32 → winit → egui → home button path without moving the system cursor.
use super::{app, home_frame};
use egui_winit::winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::windows::EventLoopBuilderExtWindows,
    window::{Window, WindowId},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::UI::{
    Controls::WM_MOUSELEAVE,
    WindowsAndMessaging::{SendMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE},
};

#[derive(Default)]
struct Reentry(Option<(Window, egui_winit::State)>);

impl ApplicationHandler for Reentry {
    #[allow(unsafe_code)]
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attributes = Window::default_attributes()
            .with_visible(false)
            .with_active(false)
            .with_inner_size(LogicalSize::new(500, 600));
        let window = event_loop.create_window(attributes).unwrap();
        let input = egui_winit::State::new(
            egui::Context::default(),
            egui::ViewportId::ROOT,
            &window,
            None,
            None,
            None,
        );
        let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
            unreachable!()
        };
        let pos = LogicalPosition::new(195, 150).to_physical::<i32>(window.scale_factor());
        let point = ((pos.y << 16) | pos.x) as isize;
        self.0 = Some((window, input));

        // SAFETY: Synchronous integer-only messages to our own hidden window on this thread.
        let send = |msg, xy| unsafe { SendMessageW(handle.hwnd.get() as _, msg, 0, xy) };
        send(WM_MOUSEMOVE, point);
        send(WM_MOUSELEAVE, 0);
        send(WM_MOUSEMOVE, point);
        send(WM_LBUTTONDOWN, point);
        send(WM_LBUTTONUP, point);
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Some((window, input)) = &mut self.0 {
            let _ = input.on_window_event(window, &event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.exit();
    }
}

#[test]
fn one_click_at_the_same_pixel_after_uncovering_home_starts_capture() {
    let mut probe = Reentry::default();
    EventLoop::builder()
        .with_any_thread(true)
        .build()
        .unwrap()
        .run_app(&mut probe)
        .unwrap();

    let (_, input) = probe.0.unwrap();
    let events = &input.egui_input().events;
    assert!(events.contains(&egui::Event::PointerGone));
    let ctx = egui::Context::default();
    let mut app = app();
    let _ = home_frame(&mut app, &ctx, vec![]);
    for event in events {
        let _ = home_frame(&mut app, &ctx, vec![event.clone()]);
    }
    assert!(app.phase.active(), "first click was lost: {events:?}");
}
