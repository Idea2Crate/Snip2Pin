//! Native, asynchronous quit confirmation. Results return through the app queue.
use raw_window_handle::WindowHandle;
use snip2pin::i18n::{Locale, Message};

pub struct Dialog;

impl Dialog {
    /// Windows owns its modal message box until the native result arrives.
    /// Keep the owner window alive and visible during that interval.
    pub fn can_dismiss(&self) -> bool {
        false
    }
}

pub fn show(
    owner: WindowHandle<'_>,
    locale: Locale,
    result: impl FnOnce(Result<bool, Message>) + Send + 'static,
) -> Result<Option<Dialog>, Message> {
    use raw_window_handle::RawWindowHandle;
    use snip2pin::i18n::Text;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDOK, MB_DEFBUTTON2, MB_ICONWARNING, MB_OKCANCEL, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
    };

    let RawWindowHandle::Win32(handle) = owner.as_raw() else {
        return Ok(None);
    };
    let title: Vec<u16> = locale
        .text(Text::QuitLockedTitle)
        .encode_utf16()
        .chain([0])
        .collect();
    let body: Vec<u16> = locale
        .text(Text::QuitLockedHelp)
        .encode_utf16()
        .chain([0])
        .collect();
    let owner = handle.hwnd.get() as usize;
    std::thread::Builder::new()
        .name("quit-confirmation".into())
        .spawn(move || {
            // SAFETY: The app keeps this HWND alive and visible until the result is
            // consumed. Both UTF-16 buffers live for the whole call. A separate
            // thread avoids nesting a Windows message loop inside eframe's borrow.
            #[allow(unsafe_code)]
            let response = unsafe {
                MessageBoxW(
                    owner as _,
                    body.as_ptr(),
                    title.as_ptr(),
                    MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND,
                )
            };
            result(if response == 0 {
                Err(Text::QuitDialogError.with(std::io::Error::last_os_error()))
            } else {
                Ok(response == IDOK)
            });
        })
        .map_err(|error| Text::QuitDialogError.with(error))?;
    Ok(Some(Dialog))
}
