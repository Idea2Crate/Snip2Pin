use snip2pin::i18n::{Message, Text};
use std::io::Write;
use std::path::{Path, PathBuf};

#[cfg_attr(target_os = "linux", path = "../linux/startup.rs")]
#[cfg_attr(target_os = "macos", path = "../macos/startup.rs")]
mod format;

pub(super) struct Entry {
    path: PathBuf,
    data: Vec<u8>,
}

impl Entry {
    pub(super) fn new(executable: &str) -> Result<Self, Message> {
        Ok(Self {
            path: format::path(executable)?,
            data: format::entry(executable)?,
        })
    }

    pub(super) fn enabled(&self) -> Result<bool, Message> {
        self.path
            .try_exists()
            .map_err(|error| error.to_string().into())
    }

    pub(super) fn write(&self, enabled: bool) -> Result<(), Message> {
        write_entry(&self.path, &self.data, enabled)
    }
}

fn write_entry(path: &Path, data: &[u8], enabled: bool) -> Result<(), Message> {
    let result = || -> Result<(), Box<dyn std::error::Error>> {
        if enabled {
            let parent = path.parent().ok_or(Message::from(Text::StartupParent))?;
            std::fs::create_dir_all(parent)?;
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(data)?;
            file.as_file().sync_all()?;
            file.persist(path)?;
        } else {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    };
    result().map_err(|error| Text::WriteStartup.with(error))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_is_disabled_until_explicitly_enabled_and_can_be_removed() {
        let directory = tempfile::tempdir().expect("isolated startup fixture");
        let startup = super::super::Startup(Entry {
            path: directory.path().join("login/entry"),
            data: format::entry("/Applications/A&B.app/Contents/MacOS/snip2pin")
                .expect("encode path"),
        });
        assert!(!startup.enabled().expect("default off"));
        assert!(startup.set_enabled(true).expect("enable temporary fixture"));
        assert_eq!(
            std::fs::read(&startup.0.path).expect("entry"),
            startup.0.data
        );
        assert!(
            !startup
                .set_enabled(false)
                .expect("disable temporary fixture")
        );
        assert!(!startup.set_enabled(false).expect("idempotent disable"));
    }
}
