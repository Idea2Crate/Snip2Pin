//! Native, asynchronous quit confirmation. Results return through the app queue.
use raw_window_handle::WindowHandle;
use snip2pin::i18n::{Locale, Message};

pub struct Dialog;

impl Dialog {
    pub fn can_dismiss(&self) -> bool {
        true
    }
}

pub fn show(
    _owner: WindowHandle<'_>,
    _locale: Locale,
    _result: impl FnOnce(Result<bool, Message>) + Send + 'static,
) -> Result<Option<Dialog>, Message> {
    // Linux has no universal native confirmation API. Keep the existing UI
    // fallback rather than requiring another GUI runtime or external command.
    Ok(None)
}
