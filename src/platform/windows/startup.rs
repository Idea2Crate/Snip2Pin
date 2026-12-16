use snip2pin::i18n::Message;

pub(super) struct Entry {
    command: String,
}

impl Entry {
    pub(super) fn new(executable_text: &str) -> Result<Self, Message> {
        Ok(Self {
            command: format!("\"{executable_text}\" --background"),
        })
    }

    pub(super) fn enabled(&self) -> Result<bool, Message> {
        let key = match windows_registry::CURRENT_USER.open(RUN_KEY) {
            Ok(key) => key,
            Err(error) if missing(&error) => return Ok(false),
            Err(error) => return Err(error.to_string().into()),
        };
        match key.get_string("Snip2Pin") {
            Ok(_) => Ok(true),
            Err(error) if missing(&error) => Ok(false),
            Err(error) => Err(error.to_string().into()),
        }
    }

    pub(super) fn write(&self, enabled: bool) -> Result<(), Message> {
        if enabled {
            windows_registry::CURRENT_USER
                .create(RUN_KEY)
                .and_then(|key| key.set_string("Snip2Pin", &self.command))
                .map_err(|error| error.to_string())?;
        } else {
            match windows_registry::CURRENT_USER
                .options()
                .write()
                .open(RUN_KEY)
                .and_then(|key| key.remove_value("Snip2Pin"))
            {
                Ok(()) => {}
                Err(error) if missing(&error) => {}
                Err(error) => return Err(error.to_string().into()),
            }
        }
        Ok(())
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn missing(error: &windows_result::Error) -> bool {
    windows_result::WIN32_ERROR::from_error(error)
        == Some(windows_result::WIN32_ERROR(
            windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND,
        ))
}

#[cfg(test)]
mod windows_tests {
    use super::missing;
    use windows_result::WIN32_ERROR;
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND};

    #[test]
    fn only_a_missing_startup_entry_is_treated_as_disabled() {
        assert!(missing(&WIN32_ERROR(ERROR_FILE_NOT_FOUND).into()));
        assert!(!missing(&WIN32_ERROR(ERROR_ACCESS_DENIED).into()));
    }
}
