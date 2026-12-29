use super::{HomeWindowBackend, Native};
use eframe::egui::{Context, Id, Rect, pos2, vec2};
use snip2pin::capture::Display;
use std::sync::{Arc, Weak};
use winit::platform::x11::EventLoopBuilderExtX11;
use winit::window::Window;

impl HomeWindowBackend for Native {
    fn configure(options: &mut eframe::NativeOptions, _background: bool) {
        // XWayland preserves window-level requests that native Wayland cannot make.
        if std::env::var_os("DISPLAY").is_some() {
            options.event_loop_builder = Some(Box::new(|builder| {
                builder.with_x11();
            }));
        }
    }

    fn bind_monitors(cc: &eframe::CreationContext<'_>) {
        if std::env::var_os("DISPLAY").is_some()
            && let Some(window) = cc.winit_window()
        {
            cc.egui_ctx
                .data_mut(|d| d.insert_temp(Id::NULL, Arc::downgrade(window)));
        }
    }

    fn sync_displays<'a>(ctx: &Context, displays: impl IntoIterator<Item = &'a mut Display>) {
        let Some(window) = ctx
            .data(|d| d.get_temp::<Weak<Window>>(Id::NULL))
            .and_then(|w| w.upgrade())
        else {
            return;
        };
        let monitors: Vec<_> = window
            .available_monitors()
            .map(|monitor| {
                let p = monitor.position();
                let s = monitor.size();
                let origin = pos2(p.x as f32, p.y as f32);
                let size = vec2(s.width as f32, s.height as f32);
                let bounds = Rect::from_min_size(origin, size);
                (bounds, monitor.scale_factor() as f32)
            })
            .collect();
        for display in displays {
            match_monitor(display, &monitors);
        }
    }
}

// XWayland and xcap can disagree on DPI. Match physical edges (xcap rounds
// each edge to a logical pixel), never monitor order or resolution alone.
fn match_monitor(display: &mut Display, monitors: &[(Rect, f32)]) {
    let bounds = display.desktop_bounds();
    let mut matches = monitors.iter().filter(|(rect, _)| {
        (rect.min - bounds.min).abs().max_elem() < display.scale
            && (rect.max - bounds.max).abs().max_elem() < display.scale
    });
    if let (Some(&(rect, scale)), None) = (matches.next(), matches.next()) {
        display.origin = rect.min.into();
        display.size = rect.size().into();
        display.scale = scale;
    }
}

#[test]
fn xwayland_uses_window_dpi_only_for_an_unambiguous_screen() {
    let mut display = Display {
        id: 7,
        origin: [0.0; 2],
        size: [1024.0, 640.0],
        scale: 1.0,
    };
    let primary = (display.desktop_bounds(), 1.25);
    let left = (primary.0.translate(vec2(-1024.0, 0.0)), 2.0);
    match_monitor(&mut display, &[left]);
    match_monitor(&mut display, &[primary, primary]);
    assert_eq!(display.scale, 1.0);
    match_monitor(&mut display, &[left, primary]);
    assert_eq!(display.logical_size(), [819.2, 512.0]);
    display.origin = [-1025.0, 0.0];
    display.size = [1025.0, 640.0];
    match_monitor(&mut display, &[primary, left]);
    assert_eq!(display.position(), [-512.0, 0.0]);
    assert_eq!(display.logical_size(), [512.0, 320.0]);
}
