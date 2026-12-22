use super::{Activation, taskbar, title};
use snip2pin::i18n::{Message, Text};
use windows_sys::Win32::Foundation::HWND;

pub(crate) fn find(id: u64) -> Result<HWND, Message> {
    windows_named(&title(id))?
        .into_iter()
        .next()
        .ok_or_else(|| Text::PinNotFound.into())
}

#[allow(unsafe_code)]
fn windows_named(title: &str) -> Result<Vec<HWND>, Message> {
    use windows_sys::{
        Win32::{
            Foundation::LPARAM,
            UI::WindowsAndMessaging::{
                EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
            },
        },
        core::BOOL,
    };

    struct Search {
        title: Vec<u16>,
        windows: Vec<HWND>,
    }

    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumWindows synchronously borrows the Search supplied below.
        let search = unsafe { &mut *(data as *mut Search) };
        let mut process = 0;
        // SAFETY: The enumeration supplies a valid HWND and process is writable.
        unsafe { GetWindowThreadProcessId(window, &mut process) };
        if process != std::process::id() {
            return 1;
        }
        // SAFETY: The HWND comes directly from the active enumeration.
        let length = unsafe { GetWindowTextLengthW(window) };
        if length <= 0 || length as usize != search.title.len() {
            return 1;
        }
        let mut title = vec![0; length as usize + 1];
        // SAFETY: title includes space for the terminator and lives for this call.
        let written = unsafe { GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32) };
        if written as usize == search.title.len() && title[..written as usize] == search.title {
            search.windows.push(window);
        }
        1
    }

    let mut search = Search {
        title: title.encode_utf16().collect(),
        windows: Vec::new(),
    };
    // SAFETY: Search stays at a stable address during synchronous enumeration.
    // Only this process's handles are returned, for immediate UI-thread use.
    unsafe { EnumWindows(Some(visit), (&mut search as *mut Search) as LPARAM) };
    Ok(search.windows)
}

enum Layer {
    Pin,
    Selection,
}

#[allow(unsafe_code)]
fn prepare_frame(window: HWND, layer: Layer) -> Result<(), Message> {
    use windows_sys::Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                HWND_TOPMOST, IsZoomed, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WINDOWPOS,
                WM_NCCALCSIZE, WM_NCDESTROY, WM_WINDOWPOSCHANGING,
            },
        },
    };

    unsafe extern "system" fn subclass(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        id: usize,
        _data: usize,
    ) -> LRESULT {
        // egui-winit enables winit's shadow on borderless Windows viewports.
        // Keep the full proposed client rect instead of shifting its rows down.
        // SAFETY: IsZoomed only inspects the HWND receiving this message.
        if message == WM_NCCALCSIZE && wparam != 0 && unsafe { IsZoomed(window) } == 0 {
            return 0;
        }
        if id == Layer::Pin as usize && message == WM_WINDOWPOSCHANGING && lparam != 0 {
            // SAFETY: This message supplies a writable WINDOWPOS until we return.
            // Change only the ordering sibling, preserving geometry and focus.
            let position = unsafe { &mut *(lparam as *mut WINDOWPOS) };
            if position.flags & SWP_NOZORDER == 0
                && let Some(after) = taskbar::replacement(window, position.hwndInsertAfter)
            {
                position.hwndInsertAfter = after;
            }
        } else if message == WM_NCDESTROY {
            // SAFETY: Remove only our callback/ID while this HWND still exists.
            unsafe { RemoveWindowSubclass(window, Some(subclass), id) };
        }
        // SAFETY: Forward all other messages to the existing subclass chain.
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }

    let after = match layer {
        // Preserve a pin's current rank if it is already below the taskbar.
        Layer::Pin => taskbar::replacement(window, window),
        Layer::Selection => Some(HWND_TOPMOST),
    };
    // SAFETY: Only our live, same-thread windows reach this call. Reusing the
    // callback and ID on the next capture updates the existing subclass.
    if unsafe { SetWindowSubclass(window, Some(subclass), layer as usize, 0) } == 0 {
        return Err(std::io::Error::last_os_error().to_string().into());
    }
    let mut flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if after.is_none() {
        flags |= SWP_NOZORDER;
    }
    // SAFETY: Recalculate the non-client area without moving or activating the window.
    if unsafe { SetWindowPos(window, after.unwrap_or_default(), 0, 0, 0, 0, flags) } == 0 {
        return Err(std::io::Error::last_os_error().to_string().into());
    }
    Ok(())
}

pub(crate) fn prepare_pin(id: u64) -> Result<(), Message> {
    prepare_frame(find(id)?, Layer::Pin)
}

pub(crate) fn raise_selection() -> Result<(), Message> {
    selection_opacity(0)?;
    for window in windows_named(snip2pin::SELECTION_WINDOW_TITLE)? {
        prepare_frame(window, Layer::Selection)?;
    }
    Ok(())
}

#[allow(unsafe_code)]
pub(crate) fn selection_opacity(alpha: u8) -> Result<(), Message> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongW, LWA_ALPHA, SetLayeredWindowAttributes, WS_EX_LAYERED,
        WS_EX_TRANSPARENT,
    };
    for window in windows_named(snip2pin::SELECTION_WINDOW_TITLE)? {
        let passthrough = WS_EX_LAYERED | WS_EX_TRANSPARENT;
        // SAFETY: Enumeration returns only this process's live selection HWNDs.
        if unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32 & passthrough == passthrough
            // SAFETY: Set only the opacity of the existing passive layered HWND.
            && unsafe { SetLayeredWindowAttributes(window, 0, alpha, LWA_ALPHA) } == 0
        {
            return Err(std::io::Error::last_os_error().to_string().into());
        }
    }
    Ok(())
}

#[allow(unsafe_code)]
pub fn activate(_: &eframe::egui::Context, id: u64, activation: Activation) -> Result<(), Message> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW, GetWindowThreadProcessId, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, WS_EX_TOPMOST,
    };
    let window = find(id)?;
    // SAFETY: These synchronous queries retain no pointers. Only this process's
    // foreground topmost window can become the stacking sibling of its pin.
    let sibling = if activation == Activation::Paste {
        HWND_TOPMOST
    } else {
        unsafe {
            let foreground = GetForegroundWindow();
            let mut process = 0;
            if !foreground.is_null() && foreground != window {
                GetWindowThreadProcessId(foreground, &mut process);
            }
            if process == std::process::id()
                && GetWindowLongW(foreground, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
            {
                foreground
            } else {
                HWND_TOPMOST
            }
        }
    };
    // SAFETY: Pins and Home share the calling UI thread's input queue. Let the
    // pin receive keys; only restore the relative stacking order below, not focus.
    unsafe { SetFocus(window) };
    // SAFETY: This reads the focus of the current UI thread without retaining data.
    if unsafe { GetFocus() } != window {
        return Err(std::io::Error::last_os_error().to_string().into());
    }
    // SAFETY: The live pin belongs to this process and this call runs on its UI
    // thread. Preserve its geometry, topmost level, and newly acquired focus.
    let raised = unsafe {
        SetWindowPos(
            window,
            sibling,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    };
    if raised == 0 {
        Err(std::io::Error::last_os_error().to_string().into())
    } else {
        Ok(())
    }
}
