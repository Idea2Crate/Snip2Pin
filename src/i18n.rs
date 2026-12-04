//! One typed catalogue shared by native UI, the browser UI and deferred messages.
use eframe::egui;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    System,
    Chinese,
    English,
}

impl Language {
    pub fn resolve(self, system: Locale) -> Locale {
        match self {
            Self::System => system,
            Self::Chinese => Locale::Chinese,
            Self::English => Locale::English,
        }
    }

    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::System => locale.text(Text::System),
            Self::Chinese => "简体中文",
            Self::English => "English",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Locale {
    Chinese,
    #[default]
    English,
}

impl Locale {
    pub fn from_preferences(locales: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        locales
            .into_iter()
            .find_map(|tag| {
                let tag = tag.as_ref().trim();
                match tag.split(['-', '_', '.', '@']).next().unwrap_or("") {
                    code if code.eq_ignore_ascii_case("zh") => Some(Self::Chinese),
                    code if code.eq_ignore_ascii_case("en") => Some(Self::English),
                    _ => None,
                }
            })
            .unwrap_or_default()
    }

    pub fn system() -> Self {
        Self::from_preferences(sys_locale::get_locales())
    }

    pub fn pin_count(self, count: usize) -> String {
        match self {
            Self::Chinese => format!("{count} 张贴图"),
            Self::English if count == 1 => "1 pin".into(),
            Self::English => format!("{count} pins"),
        }
    }
}

pub fn set_locale(ctx: &egui::Context, locale: Locale) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique("snip2pin-locale"), locale));
}

pub fn locale(ctx: &egui::Context) -> Locale {
    ctx.data(|data| data.get_temp(egui::Id::unique("snip2pin-locale")))
        .unwrap_or_default()
}

macro_rules! catalogue {
    ($($key:ident => ($en:expr, $zh:expr)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Text { $($key),+ }
        impl Locale {
            pub fn text(self, key: Text) -> &'static str {
                match (self, key) {
                    $((Self::English, Text::$key) => $en,
                      (Self::Chinese, Text::$key) => $zh),+
                }
            }
        }
        #[cfg(test)]
        const ALL_TEXT: &[Text] = &[$(Text::$key),+];
    };
}

// Brand-bearing translations share APP_NAME and keep the static text API.
// Each translated template is expanded once, when first displayed.
macro_rules! app_text {
    ("{app}") => {
        crate::APP_NAME
    };
    ($template:literal) => {{
        static TEXT: std::sync::LazyLock<String> =
            std::sync::LazyLock::new(|| $template.replace("{app}", crate::APP_NAME));
        TEXT.as_str()
    }};
}

include!("i18n/catalogue.rs");

/// Keep our messages typed until presentation; backend diagnostics remain intact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Text(Text, Option<String>),
    Context(Text, Box<Message>),
    Diagnostic(String),
    Combined(Vec<Message>),
}

impl Text {
    pub fn with(self, detail: impl std::fmt::Display) -> Message {
        Message::Text(self, Some(detail.to_string()))
    }
    pub fn context(self, detail: Message) -> Message {
        Message::Context(self, Box::new(detail))
    }
}

impl Message {
    pub fn render(&self, locale: Locale) -> String {
        match self {
            Self::Text(key, Some(value)) => locale.text(*key).replace("{value}", value),
            Self::Text(key, None) => locale.text(*key).into(),
            Self::Context(key, detail) => {
                locale.text(*key).replace("{value}", &detail.render(locale))
            }
            Self::Diagnostic(text) => text.clone(),
            Self::Combined(messages) => messages
                .iter()
                .map(|message| message.render(locale))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

impl From<Text> for Message {
    fn from(value: Text) -> Self {
        Self::Text(value, None)
    }
}
impl From<String> for Message {
    fn from(value: String) -> Self {
        Self::Diagnostic(value)
    }
}
impl From<&str> for Message {
    fn from(value: &str) -> Self {
        Self::Diagnostic(value.into())
    }
}
impl std::fmt::Display for Message {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.render(Locale::English))
    }
}
impl std::error::Error for Message {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_matching_handles_regions_encodings_and_preferred_languages() {
        for tag in ["zh", "zh-CN", "zh_Hans_CN.UTF-8", "ZH-tw", "zh-Hant-HK"] {
            assert_eq!(Locale::from_preferences([tag]), Locale::Chinese);
        }
        for tag in [
            "en",
            "en-US",
            "en_GB.UTF-8",
            "C",
            "POSIX",
            "fr-FR",
            "",
            "zhong",
        ] {
            assert_eq!(Locale::from_preferences([tag]), Locale::English);
        }
        assert_eq!(
            Locale::from_preferences(["fr-FR", "zh-CN", "en"]),
            Locale::Chinese
        );
        assert_eq!(
            Locale::from_preferences(["en-US", "zh-CN"]),
            Locale::English
        );
        assert_eq!(
            Locale::from_preferences(Vec::<String>::new()),
            Locale::English
        );
        assert_eq!(Language::default(), Language::System);
        assert_eq!(Language::English.resolve(Locale::Chinese), Locale::English);
        assert_eq!(Language::Chinese.resolve(Locale::English), Locale::Chinese);
    }

    #[test]
    fn both_catalogues_are_complete_and_messages_translate_at_presentation() {
        for key in ALL_TEXT {
            for locale in [Locale::English, Locale::Chinese] {
                assert!(!locale.text(*key).trim().is_empty(), "{key:?}");
            }
            assert_eq!(
                Locale::English.text(*key).matches("{value}").count(),
                Locale::Chinese.text(*key).matches("{value}").count()
            );
        }
        for key in [
            Text::WindowTitle,
            Text::StartupFailed,
            Text::PermissionHelp,
            Text::Quit,
            Text::QuitApp,
        ] {
            for locale in [Locale::English, Locale::Chinese] {
                assert!(locale.text(key).contains(crate::APP_NAME), "{key:?}");
                assert!(!locale.text(key).contains("{app}"), "{key:?}");
            }
        }
        let message = Text::TextureLimit.with(128);
        assert!(message.render(Locale::Chinese).contains("128 像素"));
        assert!(message.render(Locale::English).contains("128 pixels"));
        assert_eq!(Locale::English.pin_count(1), "1 pin");
        assert_eq!(Locale::English.pin_count(2), "2 pins");
    }
}
