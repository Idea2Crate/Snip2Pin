use std::{
    io::Write,
    path::{Path, PathBuf},
};

use crate::i18n::{Message, Text};
use crate::settings::{Binding, Preferences};

impl Preferences {
    fn read_saved(path: &Path) -> Result<Option<Self>, Message> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string().into()),
        };
        let value: toml::Value =
            toml::from_str(&text).map_err(|error| Message::from(error.to_string()))?;
        // Validate before Serde turns typed shortcut errors into diagnostic strings.
        if let Some(binding) = value.get("binding").and_then(toml::Value::as_str) {
            Binding::parse(binding)?;
        }
        value
            .try_into()
            .map(Some)
            .map_err(|error| error.to_string().into())
    }

    pub fn load(path: &Path) -> Result<Self, Message> {
        if let Some(preferences) =
            Self::read_saved(path).map_err(|error| Text::ReadSettings.context(error))?
        {
            return Ok(preferences);
        }
        match std::fs::read_to_string(path.with_file_name("shortcut.txt")) {
            Ok(text) => Ok(Self {
                binding: Binding::parse(&text)?,
                ..Default::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(Text::ReadLegacyShortcut.with(error)),
        }
    }

    pub fn save(self, path: &Path) -> Result<(), Message> {
        // The app may be using defaults because the existing file could not be read.
        let existing = Self::read_saved(path).map_err(|error| {
            Message::Combined(vec![
                Text::SaveSettings.context(error),
                Text::SettingsFileKept.with(path.display()),
            ])
        })?;
        let result = || -> Result<(), Box<dyn std::error::Error>> {
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            std::fs::create_dir_all(parent)?;
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(toml::to_string_pretty(&self)?.as_bytes())?;
            file.as_file().sync_all()?;
            if existing.is_some() {
                file.persist(path)?;
            } else {
                file.persist_noclobber(path)?;
            }
            Ok(())
        };
        result().map_err(|error| Text::SaveSettings.with(error))
    }
}

pub fn path() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|dirs| {
        let root = dirs.config_dir().join("Snip2Pin");
        let root = if crate::LOCAL_DEV {
            root.join("dev")
        } else {
            root
        };
        root.join("preferences.toml")
    })
}
