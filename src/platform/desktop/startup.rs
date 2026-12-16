//! Current-user login startup. Construction/read never enables startup.
use snip2pin::i18n::{Message, Text};
#[cfg(target_os = "windows")]
#[path = "../windows/startup.rs"]
mod backend;
#[cfg(not(target_os = "windows"))]
#[path = "startup_file.rs"]
mod backend;

pub struct Startup(backend::Entry);

impl Startup {
    pub fn new() -> Result<Self, Message> {
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let executable_text = executable.to_str().ok_or(Text::InvalidAppPath)?;
        backend::Entry::new(executable_text).map(Self)
    }

    pub fn enabled(&self) -> Result<bool, Message> {
        self.0.enabled()
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<bool, Message> {
        self.0.write(enabled)?;
        self.enabled()
    }
}
