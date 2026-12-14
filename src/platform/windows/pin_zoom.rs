use super::super::pin_window;
use snip2pin::{capture::DESKTOP_UNITS, i18n::Message, pin::Zoom};

pub(super) struct Window(windows_sys::Win32::Foundation::HWND);

impl Window {
    pub fn find(id: u64) -> Result<Option<Self>, Message> {
        Ok(Some(Self(pin_window::find(id)?)))
    }
    #[allow(unsafe_code)]
    pub fn apply(
        &self,
        pixels: [usize; 2],
        scale: f32,
        commands: &[Zoom],
        _editing: bool,
    ) -> Result<(), Message> {
        use eframe::egui::{Rect, pos2, vec2};
        use windows_sys::Win32::{
            Foundation::{POINT, RECT},
            Graphics::Gdi::ClientToScreen,
            UI::WindowsAndMessaging::{
                GetClientRect, GetWindowRect, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
                SetWindowPos,
            },
        };
        let window = self.0;
        let mut client = RECT::default();
        let mut frame = RECT::default();
        let mut origin = POINT::default();
        // SAFETY: find returns this process's live pin; all output structures are
        // writable and used synchronously on its UI thread.
        if unsafe {
            GetClientRect(window, &mut client) == 0
                || GetWindowRect(window, &mut frame) == 0
                || ClientToScreen(window, &mut origin) == 0
        } {
            return Err(std::io::Error::last_os_error().to_string().into());
        }
        let current = Rect::from_min_size(
            pos2(origin.x as f32, origin.y as f32) / scale,
            vec2(
                (client.right - client.left) as f32,
                (client.bottom - client.top) as f32,
            ) / scale,
        );
        let Some(target) =
            snip2pin::pin::zoom_rect(current, pixels, DESKTOP_UNITS.window_scale(scale), commands)
        else {
            return Ok(());
        };
        let inset = vec2(
            (origin.x - frame.left) as f32,
            (origin.y - frame.top) as f32,
        );
        let border = vec2(
            (frame.right - frame.left - client.right + client.left) as f32,
            (frame.bottom - frame.top - client.bottom + client.top) as f32,
        );
        let position = target.min.to_vec2() * scale - inset;
        let size = target.size() * scale + border;
        if !position.is_finite() || !size.is_finite() || size.min_elem() <= 0.0 {
            return Ok(());
        }
        // SAFETY: Same live UI-thread window, one bounds update; preserve focus,
        // stacking and ownership. No intermediate move/resize or corrective retry.
        if unsafe {
            SetWindowPos(
                window,
                std::ptr::null_mut(),
                position.x.round() as i32,
                position.y.round() as i32,
                size.x.round() as i32,
                size.y.round() as i32,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().to_string().into());
        }
        Ok(())
    }
}
