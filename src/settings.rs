use crate::i18n::{Language, Locale, Message, Text};
use crate::icon::Variant;
use eframe::egui::{self, os::OperatingSystem};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use serde::{Deserialize, Serialize};

#[cfg(not(target_arch = "wasm32"))]
#[path = "platform/desktop/settings.rs"]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Binding(pub HotKey);

impl Default for Binding {
    fn default() -> Self {
        Self::default_capture(OperatingSystem::default())
    }
}

impl Binding {
    fn standard(os: OperatingSystem, key: Code, modifiers: Modifiers) -> Self {
        let primary = if os.is_mac() {
            Modifiers::META
        } else {
            Modifiers::CONTROL
        };
        Self(HotKey::new(Some(primary | modifiers), key))
    }

    pub fn default_capture(os: OperatingSystem) -> Self {
        Self::standard(os, Code::Digit2, Modifiers::SHIFT)
    }

    pub fn unlock_all(os: OperatingSystem) -> Self {
        Self::standard(os, Code::KeyL, Modifiers::ALT | Modifiers::SHIFT)
    }

    pub fn validate_capture(self, os: OperatingSystem) -> Result<(), Message> {
        if self == Self::unlock_all(os) {
            Err(Text::ReservedUnlockShortcut.into())
        } else {
            Ok(())
        }
    }

    pub fn parse(text: &str) -> Result<Self, Message> {
        let key: HotKey = text
            .trim()
            .parse()
            .map_err(|error| Text::InvalidShortcut.with(error))?;
        if !key
            .mods
            .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META)
        {
            return Err(Text::ShortcutModifiers.into());
        }
        Ok(Self(key))
    }

    pub fn from_key(key: egui::Key, modifiers: egui::Modifiers) -> Result<Self, Message> {
        let mut parts = Vec::new();
        if modifiers.ctrl {
            parts.push("Ctrl");
        }
        if modifiers.alt {
            parts.push("Alt");
        }
        if modifiers.shift {
            parts.push("Shift");
        }
        if Self::meta_pressed(modifiers) {
            parts.push("Meta");
        }
        parts.push(match key {
            egui::Key::Equals => "Equal",
            egui::Key::OpenBracket => "BracketLeft",
            egui::Key::CloseBracket => "BracketRight",
            egui::Key::Backtick => "Backquote",
            other => other.name(),
        });
        Self::parse(&parts.join("+"))
    }

    pub fn matches(self, event: &egui::Event) -> bool {
        matches!(event, egui::Event::Key { key, physical_key, modifiers, pressed: true, repeat: false, .. }
            if Self::from_key(physical_key.unwrap_or(*key), *modifiers).ok() == Some(self))
    }

    pub(crate) fn meta_pressed(modifiers: egui::Modifiers) -> bool {
        modifiers.mac_cmd || (modifiers.command && !modifiers.ctrl)
    }

    pub(crate) fn meta_label(os: OperatingSystem) -> &'static str {
        match os {
            OperatingSystem::Mac | OperatingSystem::IOS => "Command",
            OperatingSystem::Windows => "Windows",
            _ => "Super",
        }
    }

    pub fn label(self, os: OperatingSystem) -> String {
        self.0
            .to_string()
            .split('+')
            .map(|token| match token {
                "meta" => Self::meta_label(os),
                "control" => "Ctrl",
                "shift" => "Shift",
                "alt" => "Alt",
                key if key.starts_with("Key") && key.len() == 4 => &key[3..],
                key => key.strip_prefix("Digit").unwrap_or(key),
            })
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

impl TryFrom<String> for Binding {
    type Error = Message;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Binding> for String {
    fn from(binding: Binding) -> Self {
        // Keep files readable by versions whose parser predates the Meta alias.
        binding
            .0
            .to_string()
            .split('+')
            .map(|token| if token == "meta" { "super" } else { token })
            .collect::<Vec<_>>()
            .join("+")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    const SYSTEM_FALLBACK: egui::Theme = egui::Theme::Light;

    pub fn label(self, locale: Locale) -> &'static str {
        locale.text(match self {
            Self::System => Text::System,
            Self::Light => Text::Light,
            Self::Dark => Text::Dark,
        })
    }

    fn preference(self) -> egui::ThemePreference {
        match self {
            Self::System => egui::ThemePreference::System,
            Self::Light => egui::ThemePreference::Light,
            Self::Dark => egui::ThemePreference::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    #[default]
    Auto,
    Line,
    Metal,
}

impl Icon {
    pub fn label(self, locale: Locale) -> &'static str {
        locale.text(self.text())
    }

    pub fn text(self) -> Text {
        match self {
            Self::Auto => Text::AutoIcon,
            Self::Line => Text::LineIcon,
            Self::Metal => Text::MetalIcon,
        }
    }

    pub fn resolve(self, theme: egui::Theme) -> Variant {
        match self {
            Self::Auto if theme == egui::Theme::Dark => Variant::Metal,
            Self::Auto | Self::Line => Variant::Line,
            Self::Metal => Variant::Metal,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub binding: Binding,
    pub theme: Theme,
    pub icon: Icon,
    pub language: Language,
}

impl Default for Preferences {
    fn default() -> Self {
        Self::defaults_for(OperatingSystem::default())
    }
}

impl Preferences {
    pub fn defaults_for(os: OperatingSystem) -> Self {
        Self {
            binding: Binding::default_capture(os),
            theme: Theme::default(),
            icon: Icon::default(),
            language: Language::default(),
        }
    }

    pub fn apply_appearance(self, ctx: &egui::Context, system_locale: Locale) -> Locale {
        let locale = self.language.resolve(system_locale);
        crate::i18n::set_locale(ctx, locale);
        ctx.options_mut(|options| {
            options.fallback_theme = Theme::SYSTEM_FALLBACK;
            options.theme_preference = self.theme.preference();
        });
        locale
    }
}
