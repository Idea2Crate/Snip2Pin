//! Common Controls owns placement, hover timing and mouse tracking.
#![allow(unsafe_code)]
use egui::{Context, Rect};
use std::ptr::{from_ref, null, null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ScreenToClient,
    System::Threading::GetCurrentThreadId,
    UI::{Controls::*, WindowsAndMessaging::*},
};

pub(super) struct Tool {
    window: HWND,
    owner: HWND,
    text: Vec<u16>,
}

impl Drop for Tool {
    fn drop(&mut self) {
        // SAFETY: Windows can already have destroyed an owned control when
        // closing its viewport. Only retire our still-attached control.
        unsafe {
            if GetWindow(self.window, GW_OWNER) == self.owner {
                SendMessageW(self.window, TTM_POP, 0, 0);
                DestroyWindow(self.window);
            }
        }
    }
}

impl Tool {
    pub(super) fn attach(ctx: &Context, rect: Rect, text: &str) -> Option<Self> {
        let scale = ctx.pixels_per_point();
        let (point, local) = ctx.input(|i| {
            let point = i.pointer.hover_pos()?;
            Some((
                (i.viewport().inner_rect?.min + point.to_vec2()) * scale,
                point * scale,
            ))
        })?;
        let screen = POINT {
            x: point.x.round() as i32,
            y: point.y.round() as i32,
        };
        let mut client = screen;
        let rect = rect * scale;
        // SAFETY: Resolve only the point of an egui mouse event. The checked
        // HWND belongs to our GUI thread. Structures live through synchronous
        // calls and the UTF-16 text stays valid until the control is destroyed.
        unsafe {
            let owner = WindowFromPoint(screen);
            if owner.is_null()
                || GetWindowThreadProcessId(owner, null_mut()) != GetCurrentThreadId()
                || ScreenToClient(owner, &mut client) == 0
                || (egui::pos2(client.x as f32, client.y as f32) - local).length() > 1.0
            {
                return None;
            }
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES,
            });
            let window = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
                TOOLTIPS_CLASSW,
                null(),
                WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                owner,
                null_mut(),
                null_mut(),
                null(),
            );
            if window.is_null() {
                return None;
            }
            let mut tool = Self {
                window,
                owner,
                text: text.encode_utf16().chain([0]).collect(),
            };
            // Forwarding to the owner (TTF_TRANSPARENT) loses the first click
            // on a different control. Let Windows hit-test the actual target.
            if SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA) == 0 {
                return None;
            }
            let info = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_SUBCLASS,
                hwnd: owner,
                uId: 1,
                rect: RECT {
                    left: rect.left().floor() as i32,
                    top: rect.top().floor() as i32,
                    right: rect.right().ceil() as i32,
                    bottom: rect.bottom().ceil() as i32,
                },
                lpszText: tool.text.as_mut_ptr(),
                ..Default::default()
            };
            if SendMessageW(window, TTM_ADDTOOLW, 0, from_ref(&info) as isize) == 0 {
                return None;
            }
            let width = ctx.global_style().spacing.tooltip_width * scale;
            SendMessageW(window, TTM_SETMAXTIPWIDTH, 0, width as isize);
            // The move which entered this rect predates TTF_SUBCLASS. Relay it
            // once so even a pointer that immediately stops triggers the timer.
            let event = MSG {
                hwnd: owner,
                message: WM_MOUSEMOVE,
                lParam: ((client.y as isize) << 16) | (client.x as u16 as isize),
                time: GetMessageTime() as u32,
                pt: screen,
                ..Default::default()
            };
            SendMessageW(window, TTM_RELAYEVENT, 0, from_ref(&event) as isize);
            Some(tool)
        }
    }
}
