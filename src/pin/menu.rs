//! Menu commands shared by native and application menus.
use super::{TextRecognition, can_transform};
use crate::i18n::Text;
use eframe::egui::os::OperatingSystem;
use global_hotkey::hotkey::{Code, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCommand {
    FlipHorizontal,
    FlipVertical,
    Copy,
    CopyText,
    RetryText,
    Edit,
    Cut,
    Paste,
    ToggleLock,
    RestoreSize,
    Close,
}

impl MenuCommand {
    pub const PRIMARY: [Self; 3] = [Self::Copy, Self::Edit, Self::ToggleLock];
    const SECONDARY: [Self; 6] = [
        Self::CopyText,
        Self::Cut,
        Self::Paste,
        Self::RestoreSize,
        Self::FlipHorizontal,
        Self::FlipVertical,
    ];

    pub fn secondary(recognition: &TextRecognition) -> [Self; 6] {
        let mut commands = Self::SECONDARY;
        commands[0] = Self::text_action(recognition);
        commands
    }

    pub fn shortcut(self, os: OperatingSystem) -> Option<(Modifiers, Code)> {
        let primary = if os.is_mac() {
            Modifiers::META
        } else {
            Modifiers::CONTROL
        };
        let unmodified = Modifiers::empty();
        Some(match self {
            Self::Copy => (primary, Code::KeyC),
            Self::Cut => (primary, Code::KeyX),
            Self::Paste => (primary, Code::KeyV),
            Self::Edit => (unmodified, Code::KeyE),
            Self::RestoreSize => (unmodified, Code::Digit0),
            Self::Close => (unmodified, Code::Escape),
            Self::CopyText
            | Self::RetryText
            | Self::ToggleLock
            | Self::FlipHorizontal
            | Self::FlipVertical => return None,
        })
    }

    pub fn text(self, locked: bool, recognition: &TextRecognition) -> Text {
        match self {
            Self::FlipHorizontal => Text::FlipHorizontal,
            Self::FlipVertical => Text::FlipVertical,
            Self::Copy => Text::Copy,
            Self::CopyText => match recognition {
                TextRecognition::Queued | TextRecognition::Running => Text::RecognizingImageText,
                TextRecognition::Empty => Text::NoImageText,
                TextRecognition::Unavailable => Text::ImageTextUnavailable,
                _ => Text::CopyImageText,
            },
            Self::RetryText => Text::RetryImageText,
            Self::Edit => Text::EditImage,
            Self::Cut => Text::Cut,
            Self::Paste => Text::Paste,
            Self::ToggleLock if locked => Text::Unlock,
            Self::ToggleLock => Text::Lock,
            Self::RestoreSize => Text::RestoreSize,
            Self::Close => Text::Close,
        }
    }

    pub fn text_action(recognition: &TextRecognition) -> Self {
        if matches!(recognition, TextRecognition::Failed(_)) {
            Self::RetryText
        } else {
            Self::CopyText
        }
    }

    pub fn enabled_in_menu(
        self,
        locked: bool,
        editing: bool,
        recognition: &TextRecognition,
    ) -> bool {
        match self {
            Self::Copy | Self::Paste | Self::ToggleLock => true,
            Self::CopyText => recognition.text().is_some() && !editing,
            Self::RetryText => matches!(recognition, TextRecognition::Failed(_)) && !editing,
            Self::RestoreSize | Self::FlipHorizontal | Self::FlipVertical => {
                can_transform(locked, editing)
            }
            Self::Edit | Self::Cut | Self::Close => !locked,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::FlipHorizontal => "pin-flip-horizontal",
            Self::FlipVertical => "pin-flip-vertical",
            Self::Copy => "pin-copy",
            Self::CopyText => "pin-copy-text",
            Self::RetryText => "pin-retry-text",
            Self::Edit => "pin-edit",
            Self::Cut => "pin-cut",
            Self::Paste => "pin-paste",
            Self::ToggleLock => "pin-lock",
            Self::RestoreSize => "pin-restore",
            Self::Close => "pin-close",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::PRIMARY
            .into_iter()
            .chain(Self::SECONDARY)
            .chain([Self::RetryText, Self::Close])
            .find(|command| command.key() == key)
    }
}
