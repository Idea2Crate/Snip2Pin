use super::{Activation, title};
use snip2pin::i18n::{Message, Text};

pub(crate) fn find(id: u64) -> Result<windows_sys::Win32::Foundation::HWND, Message> {
    windows_named(&title(id))?
        .into_iter()
        .next()
        .ok_or_else(|| Text::PinNotFound.into())
}

#[allow(unsafe_code)]
fn windows_named(title: &str) -> Result<Vec<windows_sys::Win32::Foundation::HWND>, Message> {
    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM},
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

#[allow(unsafe_code)]
pub(crate) fn raise_selection() -> Result<(), Message> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowPos,
    };
    selection_opacity(0)?;
    for window in windows_named(snip2pin::SELECTION_WINDOW_TITLE)? {
        // SAFETY: Only this process's live selection windows are returned, used
        // synchronously on their UI thread. Preserve geometry and focus.
        if unsafe {
            SetWindowPos(
                window,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().to_string().into());
        }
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
pub fn activate(id: u64, activation: Activation) -> Result<(), Message> {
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
