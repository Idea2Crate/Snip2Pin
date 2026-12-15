//! Native, asynchronous quit confirmation. Results return through the app queue.
use raw_window_handle::WindowHandle;
use snip2pin::i18n::{Locale, Message};

pub struct Dialog {
    alert: objc2::rc::Retained<objc2_app_kit::NSAlert>,
}

impl Dialog {
    pub fn can_dismiss(&self) -> bool {
        true
    }
}

pub fn show(
    owner: WindowHandle<'_>,
    locale: Locale,
    result: impl FnOnce(Result<bool, Message>) + Send + 'static,
) -> Result<Option<Dialog>, Message> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAlert, NSAlertSecondButtonReturn, NSView};
    use objc2_foundation::NSString;
    use raw_window_handle::RawWindowHandle;
    use snip2pin::i18n::Text;
    use std::cell::RefCell;

    let main = MainThreadMarker::new().ok_or(Text::UiThread)?;
    let RawWindowHandle::AppKit(handle) = owner.as_raw() else {
        return Ok(None);
    };
    // SAFETY: WindowHandle borrows the live host view. AppKit is accessed only
    // on the main thread; the sheet retains its owner while it is attached.
    #[allow(unsafe_code)]
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let window = view.window().ok_or(Text::QuitDialogUnavailable)?;
    if !window.isVisible() {
        return Err(Text::QuitDialogUnavailable.into());
    }
    let alert = NSAlert::new(main);
    alert.setMessageText(&NSString::from_str(locale.text(Text::QuitLockedTitle)));
    alert.setInformativeText(&NSString::from_str(locale.text(Text::QuitLockedHelp)));
    let cancel = alert.addButtonWithTitle(&NSString::from_str(locale.text(Text::Cancel)));
    cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
    let quit = alert.addButtonWithTitle(&NSString::from_str(locale.text(Text::QuitConfirm)));
    quit.setKeyEquivalent(&NSString::new());
    quit.setHasDestructiveAction(true);
    let result = RefCell::new(Some(result));
    let completion = block2::RcBlock::new(move |response| {
        // A dismissed or otherwise unrecognized response always means Cancel.
        let result = result.borrow_mut().take();
        if let Some(result) = result {
            result(Ok(response == NSAlertSecondButtonReturn));
        }
    });
    alert.beginSheetModalForWindow_completionHandler(&window, Some(&completion));
    Ok(Some(Dialog { alert }))
}

impl Drop for Dialog {
    fn drop(&mut self) {
        let sheet = self.alert.window();
        if let Some(parent) = sheet.sheetParent() {
            parent.endSheet(&sheet);
        }
    }
}
